//! Display Inspector & Window Teleport HUD (`DisplayInspectorOverlay.swift`, `DisplayInspectorModel.swift`).
//! Queries `hyprctl -j monitors` over the Hyprland socket and teleports/centers the active window.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, PolicyType,
    ScrolledWindow, Window,
};

use crate::hypr_windows;
use crate::hyprland;
use crate::panel::{show_status_from_worker, spawn_worker};
use crate::tools::helpers::{build_tool_window, copy_to_clipboard};
use crate::window_ops;

/// `DisplayInspectorMetrics.swift`.
const HUD_WIDTH: i32 = 480;
const HUD_HEIGHT: i32 = 340;
const PADDING: i32 = 14;
const ROW_GAP: i32 = 10;
const ITEM_GAP: i32 = 8;
const CARD_GAP: i32 = 8;
const CENTER_BTN_W: i32 = 82;
const MIN_WINDOW_W: i32 = 100;
const MIN_WINDOW_H: i32 = 80;
const ULTRATWIDE_RATIO: f64 = 21.0 / 9.0;
const ULTRAWIDE_TOL: f64 = 0.08;
const MAX_CLEAN_ASPECT: i32 = 32;
const NOTCHED_ASPECT_CENTER: f64 = 1.542;
const NOTCHED_ASPECT_TOL: f64 = 0.015;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayInfo {
    pub index: usize,
    pub id: i64,
    pub name: String,
    pub pixel_w: i32,
    pub pixel_h: i32,
    pub scale_percent: i32,
    pub refresh_hz: i32,
    pub is_primary: bool,
    pub x: i32,
    pub y: i32,
    pub logical_w: i32,
    pub logical_h: i32,
    pub reserved: [i32; 4],
}

impl DisplayInfo {
    pub fn orientation(&self) -> &'static str {
        if self.pixel_h > self.pixel_w {
            "Portrait"
        } else {
            "Landscape"
        }
    }

    pub fn spec_line(&self) -> String {
        let aspect = compute_aspect_ratio(self.pixel_w, self.pixel_h);
        let hz = if self.refresh_hz > 0 {
            format!("{} Hz", self.refresh_hz)
        } else {
            "-- Hz".to_owned()
        };
        format!(
            "{}x{} · {} · {} · {}% · {}",
            self.pixel_w,
            self.pixel_h,
            aspect,
            hz,
            self.scale_percent,
            self.orientation()
        )
    }

    pub fn usable_rect(&self) -> (i32, i32, i32, i32) {
        let [rl, rt, rr, rb] = self.reserved;
        let x = self.x + rl.max(0);
        let y = self.y + rt.max(0);
        let w = (self.logical_w - rl.max(0) - rr.max(0)).max(1);
        let h = (self.logical_h - rt.max(0) - rb.max(0)).max(1);
        (x, y, w, h)
    }
}

pub fn compute_aspect_ratio(width: i32, height: i32) -> String {
    if width <= 0 || height <= 0 {
        return "0:0".to_owned();
    }
    let ratio = f64::from(width) / f64::from(height);
    if (ratio - ULTRATWIDE_RATIO).abs() < ULTRAWIDE_TOL {
        return "21:9".to_owned();
    }
    let d = gcd(width, height).max(1);
    let rw = width / d;
    let rh = height / d;
    if rw == 8 && rh == 5 {
        return "16:10".to_owned();
    }
    if (rw > MAX_CLEAN_ASPECT || rh > MAX_CLEAN_ASPECT)
        && (ratio - NOTCHED_ASPECT_CENTER).abs() < NOTCHED_ASPECT_TOL
    {
        return "16:10".to_owned();
    }
    format!("{rw}:{rh}")
}

fn gcd(mut a: i32, mut b: i32) -> i32 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.abs()
}

/// Parses `j/monitors` JSON keeping refresh rate, scale, reserved insets, and primary-first order.
pub fn parse_displays(json_bytes: &[u8]) -> Vec<DisplayInfo> {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(json_bytes) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for m in list {
        let Some(name) = m.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let id = m
            .get("id")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        let pixel_w = m
            .get("width")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0) as i32;
        let pixel_h = m
            .get("height")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0) as i32;
        let scale_f = m
            .get("scale")
            .and_then(serde_json::Value::as_f64)
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(1.0);
        let refresh_hz = m
            .get("refreshRate")
            .and_then(serde_json::Value::as_f64)
            .map(|r| r.round() as i32)
            .unwrap_or(0);
        let x = m.get("x").and_then(serde_json::Value::as_i64).unwrap_or(0) as i32;
        let y = m.get("y").and_then(serde_json::Value::as_i64).unwrap_or(0) as i32;
        let reserved = m
            .get("reserved")
            .and_then(serde_json::Value::as_array)
            .filter(|a| a.len() == 4)
            .map(|a| {
                [
                    a[0].as_i64().unwrap_or(0) as i32,
                    a[1].as_i64().unwrap_or(0) as i32,
                    a[2].as_i64().unwrap_or(0) as i32,
                    a[3].as_i64().unwrap_or(0) as i32,
                ]
            })
            .unwrap_or([0, 0, 0, 0]);
        let logical_w = (f64::from(pixel_w) / scale_f).round().max(1.0) as i32;
        let logical_h = (f64::from(pixel_h) / scale_f).round().max(1.0) as i32;
        out.push(DisplayInfo {
            index: 0,
            id,
            name: name.to_owned(),
            pixel_w,
            pixel_h,
            scale_percent: (scale_f * 100.0).round() as i32,
            refresh_hz,
            is_primary: id == 0,
            x,
            y,
            logical_w,
            logical_h,
            reserved,
        });
    }
    sort_displays(out)
}

fn sort_displays(mut list: Vec<DisplayInfo>) -> Vec<DisplayInfo> {
    if !list.iter().any(|d| d.is_primary)
        && let Some(first) = list.first_mut()
    {
        first.is_primary = true;
    }
    list.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.name.cmp(&b.name))
    });
    for (i, d) in list.iter_mut().enumerate() {
        d.index = i + 1;
    }
    list
}

pub fn query_displays() -> Vec<DisplayInfo> {
    let Some(sock) = hyprland::socket_path() else {
        return Vec::new();
    };
    let Ok(resp) = hyprland::send_request(&sock, "j/monitors") else {
        return Vec::new();
    };
    parse_displays(resp.as_bytes())
}

pub fn format_technical_report(displays: &[DisplayInfo]) -> String {
    let mut lines = vec![format!(
        "Flash Display Inspector Report ({} display(s))",
        displays.len()
    )];
    for d in displays {
        let tag = if d.is_primary { " (Primary)" } else { "" };
        lines.push(format!(
            "Display {}{}: {} · {}",
            d.index,
            tag,
            d.name,
            d.spec_line()
        ));
    }
    lines.join("\n")
}

/// Computes centered window bounds on `display`, clamping size inside usable bounds.
pub fn centered_bounds(win_w: i32, win_h: i32, display: &DisplayInfo) -> (i32, i32, i32, i32) {
    let (ux, uy, uw, uh) = display.usable_rect();
    let w = win_w.max(MIN_WINDOW_W).min(uw);
    let h = win_h.max(MIN_WINDOW_H).min(uh);
    let x = ux + (uw - w) / 2;
    let y = uy + (uh - h) / 2;
    (x, y, w, h)
}

fn center_active_on_display(display: DisplayInfo) -> Result<String, String> {
    let active =
        hyprland::query_active_window().ok_or_else(|| "No active window to move.".to_owned())?;
    let clients = hypr_windows::query_clients();
    let client = clients
        .iter()
        .find(|c| c.address.eq_ignore_ascii_case(&active.address))
        .ok_or_else(|| "Active window is no longer open.".to_owned())?;
    let (x, y, w, h) = centered_bounds(client.width, client.height, &display);
    if client.fullscreen != 0 {
        let _ = hypr_windows::toggle_fullscreen_mode(&active.address, client.fullscreen == 1);
    }
    if !client.floating {
        hypr_windows::set_floating(&active.address, true)?;
    }
    hypr_windows::resize_window_exact(&active.address, w, h)?;
    hypr_windows::move_window_exact(&active.address, x, y)?;
    Ok(format!("Centered window on Display {}.", display.index))
}

pub struct DisplayInspectorWindow {
    window: Window,
    cards_box: GtkBox,
    status_label: Label,
    displays: RefCell<Vec<DisplayInfo>>,
    core: Arc<Core>,
}

impl DisplayInspectorWindow {
    pub fn open(app: &Application, core: Arc<Core>) -> Rc<Self> {
        let window = build_tool_window(app, "Display Inspector", HUD_WIDTH, HUD_HEIGHT);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(ROW_GAP)
            .width_request(HUD_WIDTH)
            .height_request(HUD_HEIGHT)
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
        let title = Label::builder()
            .label("Display Inspector & Teleport")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-tool-title"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .tooltip_text("Close (Esc)")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&title);
        header.append(&close_btn);
        shell.append(&header);

        let cards_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(CARD_GAP)
            .vexpand(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&cards_box)
            .build();
        shell.append(&scroll);

        let status_label = Label::builder()
            .label("")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-tool-subtitle"])
            .build();
        shell.append(&status_label);

        let footer = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let next_btn = Button::builder()
            .label("Next Display")
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        let copy_btn = Button::builder()
            .label("Copy Specs")
            .css_classes(["flash-tool-btn"])
            .build();
        let refresh_btn = Button::builder()
            .label("Refresh")
            .css_classes(["flash-tool-btn"])
            .build();
        footer.append(&next_btn);
        footer.append(&copy_btn);
        footer.append(&refresh_btn);
        shell.append(&footer);

        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            cards_box,
            status_label,
            displays: RefCell::new(Vec::new()),
            core,
        });

        let w_close = window.clone();
        close_btn.connect_clicked(move |_| w_close.close());

        let st_next = st.clone();
        next_btn.connect_clicked(move |_| {
            let core = Arc::clone(&st_next.core);
            spawn_worker("flash-disp-next", move || {
                let msg = match window_ops::place_window(&core, "next_display", None) {
                    Ok(Some(m)) => m,
                    Ok(None) => "Moved active window to next display.".to_owned(),
                    Err(e) => e,
                };
                glib::MainContext::default().invoke(move || {
                    crate::panel::with_app_state(move |app_st| {
                        if let Some(w) = app_st.tools.display_inspector.as_ref() {
                            w.status_label.set_text(&msg);
                        }
                    });
                });
            });
        });

        let st_copy = st.clone();
        copy_btn.connect_clicked(move |_| {
            let list = st_copy.displays.borrow();
            if list.is_empty() {
                st_copy.status_label.set_text("No displays detected.");
                return;
            }
            copy_to_clipboard(&format_technical_report(&list));
            st_copy.status_label.set_text("Copied display specs.");
        });

        let st_refresh = st.clone();
        refresh_btn.connect_clicked(move |_| st_refresh.refresh());

        let key = EventControllerKey::new();
        let w_esc = window.clone();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                w_esc.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        st.refresh();
        window.present();
        st
    }

    pub fn close(&self) {
        self.window.close();
    }

    pub fn refresh(self: &Rc<Self>) {
        spawn_worker("flash-disp-read", move || {
            let list = query_displays();
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |app_st| {
                    if let Some(st) = app_st.tools.display_inspector.as_ref() {
                        st.render(list);
                    }
                });
            });
        });
    }

    fn render(self: &Rc<Self>, list: Vec<DisplayInfo>) {
        while let Some(c) = self.cards_box.first_child() {
            self.cards_box.remove(&c);
        }
        if list.is_empty() {
            self.cards_box.append(
                &Label::builder()
                    .label("No displays detected")
                    .xalign(0.5)
                    .vexpand(true)
                    .css_classes(["flash-tool-muted"])
                    .build(),
            );
            self.status_label
                .set_text("Hyprland socket unavailable or returned no monitors.");
            *self.displays.borrow_mut() = list;
            return;
        }
        for d in &list {
            let card = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(ITEM_GAP)
                .valign(Align::Center)
                .css_classes(if d.is_primary {
                    vec!["flash-tool-card", "primary"]
                } else {
                    vec!["flash-tool-card"]
                })
                .build();
            let text_col = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(3)
                .hexpand(true)
                .build();
            let title_row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(ITEM_GAP)
                .valign(Align::Center)
                .build();
            title_row.append(
                &Label::builder()
                    .label(format!("Display {} · {}", d.index, d.name))
                    .xalign(0.0)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-tool-title"])
                    .build(),
            );
            if d.is_primary {
                title_row.append(
                    &Label::builder()
                        .label("Primary")
                        .css_classes(["flash-tool-badge", "accent"])
                        .build(),
                );
            }
            text_col.append(&title_row);
            text_col.append(
                &Label::builder()
                    .label(d.spec_line())
                    .xalign(0.0)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-tool-mono"])
                    .build(),
            );

            let center_btn = Button::builder()
                .label(format!("Center #{}", d.index))
                .width_request(CENTER_BTN_W)
                .css_classes(["flash-tool-btn"])
                .build();
            let d_clone = d.clone();
            center_btn.connect_clicked(move |_| {
                let d_c = d_clone.clone();
                spawn_worker("flash-disp-center", move || {
                    let msg = match center_active_on_display(d_c) {
                        Ok(m) | Err(m) => m,
                    };
                    show_status_from_worker(msg.clone());
                    glib::MainContext::default().invoke(move || {
                        crate::panel::with_app_state(move |app_st| {
                            if let Some(w) = app_st.tools.display_inspector.as_ref() {
                                w.status_label.set_text(&msg);
                            }
                        });
                    });
                });
            });

            card.append(&text_col);
            card.append(&center_btn);
            self.cards_box.append(&card);
        }
        self.status_label
            .set_text(&format!("{} display(s) attached.", list.len()));
        *self.displays.borrow_mut() = list;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_aspect_ratios_and_centers_clamped_windows() {
        assert_eq!(compute_aspect_ratio(1920, 1080), "16:9");
        assert_eq!(compute_aspect_ratio(2560, 1600), "16:10");
        assert_eq!(compute_aspect_ratio(3440, 1440), "21:9");
        let parsed = parse_displays(
            br#"[
                {"id":1,"name":"DP-1","width":2560,"height":1440,"scale":2,"refreshRate":144.0,"x":1920,"y":0,"reserved":[0,28,0,0]},
                {"id":0,"name":"HDMI-A-1","width":1920,"height":1080,"scale":1,"refreshRate":60.0,"x":0,"y":0,"reserved":[0,28,0,40]}
            ]"#,
        );
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].is_primary);
        assert_eq!(parsed[0].index, 1);
        assert_eq!(parsed[1].scale_percent, 200);
        let (x, y, w, h) = centered_bounds(2000, 1200, &parsed[0]);
        assert_eq!((w, h), (1920, 1012));
        assert_eq!((x, y), (0, 28));
    }
}
