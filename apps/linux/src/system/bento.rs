//! System Monitor 4-column Bento strip (`MonitorBentoView.swift` / `StitchMonitorMetrics`)
//! and root-home Bento widget strip (`WidgetStripView.swift` / `WidgetMetrics`).

use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use gtk4::cairo::{Context, LineCap, LineJoin};
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, DrawingArea, Label, Orientation};

use super::sampler::MonitorBentoSnapshot;
use crate::theme;

/// `StitchMonitorMetrics.maxHistory` = 30.
const MAX_HISTORY: usize = 30;
/// `StitchMonitorMetrics.minSparklineSamples` = 2.
const MIN_SPARKLINE_SAMPLES: usize = 2;
/// `StitchMonitorMetrics.sparkStrokeWidth` = 1.6.
const SPARK_STROKE_WIDTH: f64 = 1.6;
/// `StitchMonitorMetrics.netStrokeWidth` = 1.5.
const NET_STROKE_WIDTH: f64 = 1.5;
/// `StitchMonitorMetrics.donutSize` = 34.
const DONUT_SIZE: i32 = 34;
/// `StitchMonitorMetrics.donutStrokeWidth` = 3.5.
const DONUT_STROKE_WIDTH: f64 = 3.5;
/// `StitchMonitorMetrics.progressHeight` = 8.
const PROGRESS_HEIGHT: i32 = 8;
/// `StitchMonitorMetrics.netFloorBytesPerSec` = 1024.
const NET_FLOOR_BPS: f64 = 1024.0;
const BYTES_PER_GIB: f64 = 1_073_741_824.0;
const BYTES_PER_GB: f64 = 1_000_000_000.0;
const BYTES_PER_MB: f64 = 1_000_000.0;
const BYTES_PER_KB: f64 = 1_000.0;

fn set_rgb_alpha(cr: &Context, rgb: u32, alpha: f64) {
    let r = ((rgb >> 16) & 0xFF) as f64 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f64 / 255.0;
    let b = (rgb & 0xFF) as f64 / 255.0;
    cr.set_source_rgba(r, g, b, alpha);
}

#[derive(Clone, Copy)]
enum SparkPalette {
    Success,
    Accent,
}

fn draw_sparkline(cr: &Context, w: f64, h: f64, samples: &[f64], palette: SparkPalette) {
    if samples.len() < MIN_SPARKLINE_SAMPLES || w <= 0.0 || h <= 0.0 {
        return;
    }
    let p = theme::current_palette();
    let (stroke_rgb, fill_alpha, stroke_w) = match palette {
        SparkPalette::Success => (
            p.status_success,
            if p.dark { 0.14 } else { 0.12 },
            SPARK_STROKE_WIDTH,
        ),
        SparkPalette::Accent => (
            p.accent_fill,
            if p.dark { 0.10 } else { 0.08 },
            NET_STROKE_WIDTH,
        ),
    };
    let step = w / (samples.len() - 1) as f64;
    let usable_h = (h - stroke_w).max(0.0);

    cr.new_path();
    cr.move_to(0.0, h);
    for (idx, &val) in samples.iter().enumerate() {
        let x = idx as f64 * step;
        let y = h - val.clamp(0.0, 1.0) * usable_h - stroke_w * 0.5;
        cr.line_to(x, y);
    }
    cr.line_to(w, h);
    cr.close_path();
    set_rgb_alpha(cr, stroke_rgb, fill_alpha);
    let _ = cr.fill();

    cr.new_path();
    for (idx, &val) in samples.iter().enumerate() {
        let x = idx as f64 * step;
        let y = h - val.clamp(0.0, 1.0) * usable_h - stroke_w * 0.5;
        if idx == 0 {
            cr.move_to(x, y);
        } else {
            cr.line_to(x, y);
        }
    }
    set_rgb_alpha(cr, stroke_rgb, 1.0);
    cr.set_line_width(stroke_w);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    let _ = cr.stroke();
}

fn draw_donut(cr: &Context, w: f64, h: f64, fraction: f64) {
    let side = w.min(h);
    if side <= DONUT_STROKE_WIDTH {
        return;
    }
    let p = theme::current_palette();
    let cx = w * 0.5;
    let cy = h * 0.5;
    let radius = (side - DONUT_STROKE_WIDTH) * 0.5;

    cr.new_path();
    cr.arc(cx, cy, radius, 0.0, 2.0 * PI);
    cr.set_line_width(DONUT_STROKE_WIDTH);
    if p.dark {
        set_rgb_alpha(cr, p.highlight, 0.08);
    } else {
        set_rgb_alpha(cr, p.stroke_divider, 1.0);
    }
    let _ = cr.stroke();

    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.001 {
        let start = -FRAC_PI_2;
        let end = start + frac * 2.0 * PI;
        cr.new_path();
        cr.arc(cx, cy, radius, start, end);
        cr.set_line_width(DONUT_STROKE_WIDTH);
        cr.set_line_cap(LineCap::Round);
        set_rgb_alpha(cr, p.accent_fill, 1.0);
        let _ = cr.stroke();
    }
}

fn draw_progress(cr: &Context, w: f64, h: f64, fraction: f64) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let p = theme::current_palette();
    let bar_h = h.min(PROGRESS_HEIGHT as f64);
    let y = (h - bar_h) * 0.5;
    let r = bar_h * 0.5;

    rounded_bar(cr, 0.0, y, w, bar_h, r);
    set_rgb_alpha(cr, p.fill_control, 1.0);
    let _ = cr.fill();

    let fill_w = (w * fraction.clamp(0.0, 1.0)).max(if fraction > 0.0 { bar_h } else { 0.0 });
    if fill_w > 0.0 {
        rounded_bar(cr, 0.0, y, fill_w.min(w), bar_h, r);
        set_rgb_alpha(cr, p.status_success, 1.0);
        let _ = cr.fill();
    }
}

fn rounded_bar(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let rad = r.min(w * 0.5).min(h * 0.5);
    cr.new_path();
    cr.arc(x + w - rad, y + rad, rad, -FRAC_PI_2, 0.0);
    cr.arc(x + w - rad, y + h - rad, rad, 0.0, FRAC_PI_2);
    cr.arc(x + rad, y + h - rad, rad, FRAC_PI_2, PI);
    cr.arc(x + rad, y + rad, rad, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

fn short_rate(bps: f64) -> String {
    if bps >= BYTES_PER_GB {
        format!("{:.1} GB/s", bps / BYTES_PER_GB)
    } else if bps >= BYTES_PER_MB {
        format!("{:.1} MB/s", bps / BYTES_PER_MB)
    } else {
        format!("{} KB/s", (bps / BYTES_PER_KB).round() as u64)
    }
}

/// 4-column Bento strip rendered above rows in `Scope::Monitor`.
pub struct MonitorBento {
    pub root: GtkBox,
    cpu_meta: Label,
    cpu_val: Label,
    cpu_footer: Label,
    cpu_samples: Rc<RefCell<Vec<f64>>>,
    cpu_area: DrawingArea,
    ram_meta: Label,
    ram_val: Label,
    ram_footer: Label,
    ram_frac: Rc<RefCell<f64>>,
    ram_area: DrawingArea,
    net_val: Label,
    net_footer: Label,
    net_raw_samples: Vec<f64>,
    net_samples: Rc<RefCell<Vec<f64>>>,
    net_area: DrawingArea,
    power_title: Label,
    power_meta: Label,
    power_val: Label,
    power_footer: Label,
    power_frac: Rc<RefCell<f64>>,
    power_area: DrawingArea,
}

impl MonitorBento {
    pub fn new() -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(10) // StitchMonitorMetrics.cardGap (10 pt)
            .homogeneous(true)
            .hexpand(true)
            .visible(false)
            .css_classes(["flash-monitor-bento"])
            .build();

        let (cpu_card, _, cpu_meta, cpu_val, cpu_footer, cpu_graph_slot) = make_card("CPU", false);
        let cpu_samples = Rc::new(RefCell::new(Vec::<f64>::new()));
        let cpu_samples_draw = cpu_samples.clone();
        let cpu_area = DrawingArea::builder()
            .hexpand(true)
            .height_request(28)
            .build();
        cpu_area.set_draw_func(move |_, cr, w, h| {
            draw_sparkline(
                cr,
                w as f64,
                h as f64,
                &cpu_samples_draw.borrow(),
                SparkPalette::Success,
            );
        });
        cpu_graph_slot.append(&cpu_area);

        let (ram_card, _, ram_meta, ram_val, ram_footer, ram_graph_slot) = make_inline_card("RAM");
        let ram_frac = Rc::new(RefCell::new(0.0_f64));
        let ram_frac_draw = ram_frac.clone();
        let ram_area = DrawingArea::builder()
            .width_request(DONUT_SIZE)
            .height_request(DONUT_SIZE)
            .valign(Align::Center)
            .build();
        ram_area.set_draw_func(move |_, cr, w, h| {
            draw_donut(cr, w as f64, h as f64, *ram_frac_draw.borrow());
        });
        ram_graph_slot.append(&ram_area);

        let (net_card, _, net_meta, net_val, net_footer, net_graph_slot) =
            make_card("NETWORK", true);
        net_meta.set_text("live");
        let net_samples = Rc::new(RefCell::new(Vec::<f64>::new()));
        let net_samples_draw = net_samples.clone();
        let net_area = DrawingArea::builder()
            .hexpand(true)
            .height_request(26)
            .build();
        net_area.set_draw_func(move |_, cr, w, h| {
            draw_sparkline(
                cr,
                w as f64,
                h as f64,
                &net_samples_draw.borrow(),
                SparkPalette::Accent,
            );
        });
        net_graph_slot.append(&net_area);

        let (power_card, power_title, power_meta, power_val, power_footer, power_graph_slot) =
            make_card("BATTERY", false);
        let power_frac = Rc::new(RefCell::new(0.0_f64));
        let power_frac_draw = power_frac.clone();
        let power_area = DrawingArea::builder()
            .hexpand(true)
            .height_request(14)
            .valign(Align::Center)
            .build();
        power_area.set_draw_func(move |_, cr, w, h| {
            draw_progress(cr, w as f64, h as f64, *power_frac_draw.borrow());
        });
        power_graph_slot.append(&power_area);

        root.append(&cpu_card);
        root.append(&ram_card);
        root.append(&net_card);
        root.append(&power_card);

        let mut me = Self {
            root,
            cpu_meta,
            cpu_val,
            cpu_footer,
            cpu_samples,
            cpu_area,
            ram_meta,
            ram_val,
            ram_footer,
            ram_frac,
            ram_area,
            net_val,
            net_footer,
            net_raw_samples: Vec::new(),
            net_samples,
            net_area,
            power_title,
            power_meta,
            power_val,
            power_footer,
            power_frac,
            power_area,
        };
        me.clear();
        me
    }

    pub fn set_visible(&self, visible: bool) {
        self.root.set_visible(visible);
    }

    pub fn update(&mut self, snap: &MonitorBentoSnapshot) {
        if let Some(pct) = snap.cpu_percent {
            self.cpu_val.set_text(&format!("{}%", pct.round() as u32));
            let meta = if let Some(ref t) = snap.temperature {
                format!("{}c \u{00B7} {:.0}\u{00B0}C", snap.cpu_cores, t.celsius)
            } else {
                format!("{} cores", snap.cpu_cores)
            };
            self.cpu_meta.set_text(&meta);
            self.cpu_footer.set_text("");
            let mut h = self.cpu_samples.borrow_mut();
            h.push((pct / 100.0).clamp(0.0, 1.0));
            if h.len() > MAX_HISTORY {
                h.remove(0);
            }
            drop(h);
            self.cpu_area.queue_draw();
        } else {
            self.cpu_val.set_text("\u{2014}");
            self.cpu_meta.set_text(&format!("{} cores", snap.cpu_cores));
            self.cpu_footer.set_text("Measuring\u{2026}");
        }

        let mem_ratio = if snap.memory_total_bytes > 0 {
            (snap.memory_used_bytes as f64 / snap.memory_total_bytes as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.ram_val
            .set_text(&format!("{}%", (mem_ratio * 100.0).round() as u32));
        self.ram_meta.set_text(&format!(
            "{:.1} / {:.0} GB",
            snap.memory_used_bytes as f64 / BYTES_PER_GIB,
            snap.memory_total_bytes as f64 / BYTES_PER_GIB
        ));
        self.ram_footer.set_text("Memory used");
        *self.ram_frac.borrow_mut() = mem_ratio;
        self.ram_area.queue_draw();

        if let (Some(rx), Some(tx)) = (snap.net_rx_bytes_per_sec, snap.net_tx_bytes_per_sec) {
            self.net_val
                .set_text(&format!("\u{2193} {}", short_rate(rx)));
            self.net_footer
                .set_text(&format!("\u{2191} {}", short_rate(tx)));
            self.net_raw_samples.push((rx + tx).max(0.0));
            if self.net_raw_samples.len() > MAX_HISTORY {
                self.net_raw_samples.remove(0);
            }
            let peak = self
                .net_raw_samples
                .iter()
                .copied()
                .fold(NET_FLOOR_BPS, f64::max);
            let mut h = self.net_samples.borrow_mut();
            h.clear();
            h.extend(
                self.net_raw_samples
                    .iter()
                    .map(|v| (*v / peak).clamp(0.0, 1.0)),
            );
            drop(h);
            self.net_area.queue_draw();
        } else {
            self.net_val.set_text("\u{2193} 0 KB/s");
            self.net_footer.set_text("\u{2191} 0 KB/s");
        }

        if snap.has_battery {
            self.power_title.set_text("BATTERY");
            let state = if snap.battery_charging {
                "Charging"
            } else if snap.battery_on_power {
                "On AC"
            } else {
                "On battery"
            };
            self.power_val
                .set_text(&format!("{}%", snap.battery_percent));
            self.power_meta.set_text(state);
            if snap.battery_charging {
                self.power_meta.add_css_class("ok");
            } else {
                self.power_meta.remove_css_class("ok");
            }
            self.power_footer.set_text(if snap.battery_charging {
                "Connected to power"
            } else {
                "Battery power"
            });
            *self.power_frac.borrow_mut() = (snap.battery_percent as f64 / 100.0).clamp(0.0, 1.0);
        } else if snap.has_disk && snap.disk_total_bytes > 0 {
            let used = snap
                .disk_total_bytes
                .saturating_sub(snap.disk_available_bytes.min(snap.disk_total_bytes));
            let frac = (used as f64 / snap.disk_total_bytes as f64).clamp(0.0, 1.0);
            self.power_title.set_text("DISK");
            self.power_val
                .set_text(&format!("{}%", (frac * 100.0).round() as u32));
            self.power_meta.set_text("Used");
            self.power_meta.remove_css_class("ok");
            self.power_footer.set_text(&snap.disk_name);
            *self.power_frac.borrow_mut() = frac;
        }
        self.power_area.queue_draw();
    }

    /// Seeds normalized network sparkline samples so the draw callback stays stateless.
    pub fn seed_demo(&self) {
        let cpu = [0.12, 0.18, 0.14, 0.28, 0.22, 0.34, 0.29, 0.24, 0.31, 0.27];
        let net = [0.08, 0.15, 0.12, 0.42, 0.65, 0.38, 0.51, 0.29, 0.44, 0.36];
        *self.cpu_samples.borrow_mut() = cpu.to_vec();
        *self.net_samples.borrow_mut() = net.to_vec();
        let snap = MonitorBentoSnapshot {
            cpu_percent: Some(27.0),
            cpu_cores: 16,
            memory_used_bytes: 18_200_000_000,
            memory_total_bytes: 34_359_738_368,
            net_rx_bytes_per_sec: Some(2_400_000.0),
            net_tx_bytes_per_sec: Some(420_000.0),
            has_battery: false,
            battery_percent: 0,
            battery_on_power: false,
            battery_charging: false,
            has_disk: true,
            disk_available_bytes: 612_000_000_000,
            disk_total_bytes: 1_000_000_000_000,
            disk_name: "/".to_owned(),
            temperature: Some(super::sampler::TemperatureReading {
                label: "k10temp".to_owned(),
                celsius: 48.0,
            }),
        };
        self.cpu_val.set_text("27%");
        self.cpu_meta.set_text("16c \u{00B7} 48\u{00B0}C");
        self.cpu_footer.set_text("");
        self.ram_val.set_text("53%");
        self.ram_meta.set_text("16.9 / 32 GB");
        self.ram_footer.set_text("Memory used");
        *self.ram_frac.borrow_mut() = 0.53;
        self.net_val.set_text("\u{2193} 2.4 MB/s");
        self.net_footer.set_text("\u{2191} 420 KB/s");
        self.power_title.set_text("DISK");
        self.power_val.set_text("39%");
        self.power_meta.set_text("Used");
        self.power_footer.set_text(&snap.disk_name);
        *self.power_frac.borrow_mut() = 0.39;
        self.cpu_area.queue_draw();
        self.ram_area.queue_draw();
        self.net_area.queue_draw();
        self.power_area.queue_draw();
    }

    pub fn clear(&mut self) {
        self.cpu_samples.borrow_mut().clear();
        self.net_raw_samples.clear();
        self.net_samples.borrow_mut().clear();
        *self.ram_frac.borrow_mut() = 0.0;
        *self.power_frac.borrow_mut() = 0.0;
        self.cpu_val.set_text("\u{2014}");
        self.cpu_meta.set_text("");
        self.cpu_footer.set_text("Measuring\u{2026}");
        self.ram_val.set_text("\u{2014}");
        self.ram_meta.set_text("");
        self.ram_footer.set_text("");
        self.net_val.set_text("\u{2014}");
        self.net_footer.set_text("");
        self.power_val.set_text("\u{2014}");
        self.power_meta.set_text("");
        self.power_footer.set_text("");
        self.cpu_area.queue_draw();
        self.ram_area.queue_draw();
        self.net_area.queue_draw();
        self.power_area.queue_draw();
    }
}

fn make_card(title: &str, dual_rate: bool) -> (GtkBox, Label, Label, Label, Label, GtkBox) {
    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4) // StitchMonitorMetrics.innerGap (4 pt)
        .hexpand(true)
        .css_classes(["flash-monitor-card"])
        .build();
    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4)
        .build();
    let title_lbl = Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-monitor-eyebrow"])
        .build();
    let meta_lbl = Label::builder()
        .label("")
        .xalign(1.0)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes(["flash-monitor-meta"])
        .build();
    header.append(&title_lbl);
    header.append(&meta_lbl);

    let val_lbl = Label::builder()
        .label("\u{2014}")
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes([if dual_rate {
            "flash-monitor-rate"
        } else {
            "flash-monitor-value"
        }])
        .build();
    let footer_lbl = Label::builder()
        .label("")
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes([if dual_rate {
            "flash-monitor-meta"
        } else {
            "flash-monitor-eyebrow"
        }])
        .build();
    let graph_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .vexpand(true)
        .valign(Align::End)
        .build();

    card.append(&header);
    card.append(&val_lbl);
    if dual_rate {
        card.append(&footer_lbl);
        card.append(&graph_slot);
    } else {
        card.append(&graph_slot);
        card.append(&footer_lbl);
    }
    (card, title_lbl, meta_lbl, val_lbl, footer_lbl, graph_slot)
}

fn make_inline_card(title: &str) -> (GtkBox, Label, Label, Label, Label, GtkBox) {
    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4) // StitchMonitorMetrics.innerGap (4 pt)
        .hexpand(true)
        .css_classes(["flash-monitor-card"])
        .build();
    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4)
        .build();
    let title_lbl = Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-monitor-eyebrow"])
        .build();
    let meta_lbl = Label::builder()
        .label("")
        .xalign(1.0)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes(["flash-monitor-meta"])
        .build();
    header.append(&title_lbl);
    header.append(&meta_lbl);

    let mid = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4)
        .vexpand(true)
        .valign(Align::Center)
        .build();
    let val_lbl = Label::builder()
        .label("\u{2014}")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-monitor-value"])
        .build();
    let graph_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .valign(Align::Center)
        .build();
    mid.append(&val_lbl);
    mid.append(&graph_slot);

    let footer_lbl = Label::builder()
        .label("")
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes(["flash-monitor-eyebrow"])
        .build();

    card.append(&header);
    card.append(&mid);
    card.append(&footer_lbl);
    (card, title_lbl, meta_lbl, val_lbl, footer_lbl, graph_slot)
}
