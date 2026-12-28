//! Full Root Search Bento Widget surface shared by the launcher and Settings > Widgets preview.
//! Renders all 9 built-in widgets (`now_playing`, `next_event`, `pinned_notes`, `weather`,
//! `system_monitor`, `world_clock`, `focus_timer`, `clipboard_quick`) plus
//! `plugin:<id>` slots, matching `WidgetStripView.swift` and `WidgetMetrics.swift`.

use std::cell::{Cell, RefCell};
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use gtk4::cairo::LineCap;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, DrawingArea, Label, Orientation};
use serde_json::{Value as JsonValue, json};

use super::sampler::MonitorBentoSnapshot;
use crate::theme;
use crate::tokens;

/// `WidgetMetrics.cardGap` (from `FlashTokens.Widgets.cardGap`).
const CARD_GAP: i32 = tokens::widgets::CARD_GAP as i32;
/// `WidgetMetrics.ringCompactSize` = 28, `ringCompactStroke` = 2.5.
const RING_SZ: i32 = 28;
const RING_STROKE: f64 = 2.5;
/// `WidgetMetrics.statusDotSize` = 5.
const DOT_SZ: i32 = 5;
/// `WidgetMetrics.canvasMaxPerPage` (strip shows up to 4; grid shows up to 2 rows).
const MAX_STRIP_CARDS: usize = 4;
const MAX_GRID_CARDS: usize = 6;

#[derive(Debug, Clone, Default)]
pub struct WidgetInlineActionDto {
    pub id: String,
    pub label: String,
    pub target: String,
    pub style: String,
}

#[derive(Debug, Clone, Default)]
pub struct WidgetCardDto {
    pub id: String,
    pub kind: String,
    pub slot: u8,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub status_kind: String,
    pub action_id: String,
    pub action_target: String,
    pub actions: Vec<WidgetInlineActionDto>,
    pub payload: JsonValue,
}

#[derive(Debug, Clone, Default)]
pub struct WidgetsSnapshotDto {
    pub enabled: bool,
    pub layout: String,
    pub shortcut_display: String,
    pub order: Vec<String>,
    pub cards: Vec<WidgetCardDto>,
}

impl WidgetsSnapshotDto {
    pub fn from_json(val: &JsonValue) -> Self {
        let enabled = val
            .get("enabled")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let layout = val
            .get("layout")
            .and_then(JsonValue::as_str)
            .unwrap_or("strip")
            .to_owned();
        let shortcut_display = val
            .get("shortcut_display")
            .and_then(JsonValue::as_str)
            .unwrap_or("on_modifier")
            .to_owned();
        let order = str_array(val.get("order"));
        let cards = val
            .get("cards")
            .and_then(JsonValue::as_array)
            .map(|arr| arr.iter().filter_map(parse_card).collect())
            .unwrap_or_default();
        Self {
            enabled,
            layout,
            shortcut_display,
            order,
            cards,
        }
    }
}

fn str_array(v: Option<&JsonValue>) -> Vec<String> {
    v.and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_card(v: &JsonValue) -> Option<WidgetCardDto> {
    Some(WidgetCardDto {
        id: v.get("id")?.as_str()?.to_owned(),
        kind: v
            .get("kind")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        slot: v.get("slot").and_then(JsonValue::as_u64).unwrap_or(0) as u8,
        title: v
            .get("title")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        subtitle: v
            .get("subtitle")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        badge: v
            .get("badge")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        status_kind: v
            .get("status_kind")
            .and_then(JsonValue::as_str)
            .unwrap_or("idle")
            .to_owned(),
        action_id: v
            .get("action_id")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        action_target: v
            .get("action_target")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        actions: v
            .get("actions")
            .and_then(JsonValue::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| {
                        Some(WidgetInlineActionDto {
                            id: a.get("id")?.as_str()?.to_owned(),
                            label: a
                                .get("label")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            target: a
                                .get("target")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            style: a
                                .get("style")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("secondary")
                                .to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
        payload: v.get("payload").cloned().unwrap_or_else(|| json!({})),
    })
}

pub type WidgetActionCb = Rc<dyn Fn(String, String)>;

/// Live launcher Root Search Bento widget surface supporting all 9 built-in widgets + plugins.
pub struct WidgetStrip {
    pub root: GtkBox,
    snapshot: Rc<RefCell<WidgetsSnapshotDto>>,
    last_sys: Rc<RefCell<Option<MonitorBentoSnapshot>>>,
    last_media: Rc<RefCell<Option<(String, String, bool)>>>,
    page: Rc<Cell<usize>>,
    modifier_held: Rc<Cell<bool>>,
    on_action: WidgetActionCb,
}

impl WidgetStrip {
    pub fn new(on_open_monitor: impl Fn() + 'static, on_open_media: impl Fn() + 'static) -> Self {
        let on_mon = Rc::new(on_open_monitor);
        let on_med = Rc::new(on_open_media);
        let on_action: WidgetActionCb =
            Rc::new(move |action_id, target| match action_id.as_str() {
                "open_monitor" => on_mon(),
                "media_toggle" if target.is_empty() => on_med(),
                _ => {
                    let act = action_id.clone();
                    let tgt = target.clone();
                    crate::panel::with_app_state(move |st| {
                        st.dispatch_widget_action(&act, &tgt);
                    });
                }
            });
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(CARD_GAP)
            .hexpand(true)
            .visible(false)
            .css_classes(["flash-widget-strip"])
            .build();
        Self {
            root,
            snapshot: Rc::new(RefCell::new(WidgetsSnapshotDto::default())),
            last_sys: Rc::new(RefCell::new(None)),
            last_media: Rc::new(RefCell::new(None)),
            page: Rc::new(Cell::new(0)),
            modifier_held: Rc::new(Cell::new(false)),
            on_action,
        }
    }

    pub fn set_visible(&self, show_sys: bool, show_media: bool) {
        let has_cards = !self.snapshot.borrow().cards.is_empty();
        self.root.set_visible(show_sys || show_media || has_cards);
    }

    pub fn update_snapshot(&self, snap: WidgetsSnapshotDto) {
        let enabled = snap.enabled && !snap.cards.is_empty();
        *self.snapshot.borrow_mut() = snap;
        if !enabled {
            self.root.set_visible(false);
            clear_box(&self.root);
            return;
        }
        self.render();
        self.root.set_visible(true);
    }

    pub fn update_system(&self, snap: &MonitorBentoSnapshot) {
        *self.last_sys.borrow_mut() = Some(snap.clone());
        if self.root.is_visible() {
            self.render();
        }
    }

    pub fn update_media(&self, title: &str, subtitle: &str, playing: bool) {
        *self.last_media.borrow_mut() = Some((title.to_owned(), subtitle.to_owned(), playing));
        if self.root.is_visible() {
            self.render();
        }
    }

    pub fn set_modifier_held(&self, held: bool) {
        if self.modifier_held.replace(held) != held && self.root.is_visible() {
            self.render();
        }
    }

    /// Triggers the card assigned to `slot` (`1..=9`), matching macOS `PanelCommand.openWidget`.
    pub fn trigger_slot(&self, slot: u8) -> bool {
        let target = {
            let snap = self.snapshot.borrow();
            if !snap.enabled {
                return false;
            }
            snap.cards
                .iter()
                .find(|c| c.slot == slot && !c.action_id.is_empty())
                .map(|c| (c.action_id.clone(), c.action_target.clone()))
        };
        if let Some((action_id, action_target)) = target {
            (self.on_action)(action_id, action_target);
            true
        } else {
            false
        }
    }

    fn render(&self) {
        let mut snap = self.snapshot.borrow().clone();
        // Overlay live Linux Monitor and MPRIS samples onto the snapshot cards.
        let sys_opt = self.last_sys.borrow().clone();
        let media_opt = self.last_media.borrow().clone();
        for card in &mut snap.cards {
            if card.id == "system_monitor"
                && let Some(ref s) = sys_opt
            {
                let cpu = s.cpu_percent.map_or(0, |v| v.round() as i64).clamp(0, 100);
                let ram = s.memory_percent().round().clamp(0.0, 100.0) as i64;
                let bat = if s.has_battery {
                    Some(i64::from(s.battery_percent))
                } else {
                    None
                };
                card.title = format!("CPU {cpu}%");
                card.badge = format!("{cpu}%");
                card.status_kind = if cpu >= 85 || ram >= 85 {
                    "urgent"
                } else {
                    "live"
                }
                .to_owned();
                card.subtitle = if let Some(b) = bat {
                    format!("RAM {ram}% \u{00B7} BAT {b}%")
                } else {
                    format!("RAM {ram}%")
                };
                if let Some(o) = card.payload.as_object_mut() {
                    o.insert("sampled".to_owned(), json!(true));
                    o.insert("cpu_percent".to_owned(), json!(cpu));
                    o.insert("ram_percent".to_owned(), json!(ram));
                    if let Some(b) = bat {
                        o.insert("battery_percent".to_owned(), json!(b));
                    }
                }
            } else if card.id == "now_playing"
                && let Some((ref t, ref sub, playing)) = media_opt
                && !t.is_empty()
            {
                card.title = t.clone();
                card.subtitle = sub.clone();
                card.badge = if playing { "Playing" } else { "Paused" }.to_owned();
                card.status_kind = if playing { "live" } else { "paused" }.to_owned();
                if let Some(o) = card.payload.as_object_mut() {
                    o.insert("playing".to_owned(), json!(playing));
                }
            }
        }
        let show_keycap = match snap.shortcut_display.as_str() {
            "always" => true,
            "off" => false,
            _ => self.modifier_held.get(),
        };
        let per_page = if snap.layout == "grid" {
            MAX_GRID_CARDS
        } else {
            MAX_STRIP_CARDS
        };
        let total_pages = snap.cards.len().div_ceil(per_page).max(1);
        let cur_page = self.page.get().min(total_pages - 1);
        self.page.set(cur_page);

        clear_box(&self.root);
        let surface = build_surface(
            &snap.cards,
            &snap.layout,
            show_keycap,
            cur_page,
            true,
            &self.on_action,
        );
        self.root.append(&surface);

        if total_pages > 1 {
            let pager = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(6)
                .halign(Align::Center)
                .css_classes(["flash-widget-pager"])
                .build();
            for p_idx in 0..total_pages {
                let dot = Button::builder()
                    .can_focus(false)
                    .css_classes(if p_idx == cur_page {
                        vec!["flash-widget-pager-dot", "active"]
                    } else {
                        vec!["flash-widget-pager-dot"]
                    })
                    .build();
                let pg = self.page.clone();
                let root_ref = self.root.clone();
                let snap_ref = self.snapshot.clone();
                let mod_ref = self.modifier_held.clone();
                let cb = self.on_action.clone();
                dot.connect_clicked(move |_| {
                    pg.set(p_idx);
                    let s = snap_ref.borrow();
                    let sk = match s.shortcut_display.as_str() {
                        "always" => true,
                        "off" => false,
                        _ => mod_ref.get(),
                    };
                    clear_box(&root_ref);
                    root_ref.append(&build_surface(&s.cards, &s.layout, sk, p_idx, true, &cb));
                });
                pager.append(&dot);
            }
            self.root.append(&pager);
        }
    }
}

/// Shared pure builder used by both the launcher and Settings > Widgets Live Launcher Canvas.
pub fn build_surface(
    cards: &[WidgetCardDto],
    layout: &str,
    show_keycap: bool,
    page: usize,
    interactive: bool,
    on_action: &WidgetActionCb,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(CARD_GAP)
        .hexpand(true)
        .build();
    let per_page = if layout == "grid" {
        MAX_GRID_CARDS
    } else {
        MAX_STRIP_CARDS
    };
    let start = page * per_page;
    let slice: Vec<&WidgetCardDto> = cards.iter().skip(start).take(per_page).collect();
    if slice.is_empty() {
        return wrap;
    }

    if layout == "grid" && slice.len() > 3 {
        let mid = slice.len().div_ceil(2);
        let row1 = build_card_row(&slice[..mid], show_keycap, interactive, on_action);
        let row2 = build_card_row(&slice[mid..], show_keycap, interactive, on_action);
        wrap.append(&row1);
        wrap.append(&row2);
    } else {
        wrap.append(&build_card_row(&slice, show_keycap, interactive, on_action));
    }
    wrap
}

fn build_card_row(
    cards: &[&WidgetCardDto],
    show_keycap: bool,
    interactive: bool,
    on_action: &WidgetActionCb,
) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(CARD_GAP)
        .homogeneous(true)
        .hexpand(true)
        .build();
    for card in cards {
        row.append(&build_card_widget(
            card,
            show_keycap,
            interactive,
            on_action,
        ));
    }
    row
}

fn build_card_widget(
    card: &WidgetCardDto,
    show_keycap: bool,
    interactive: bool,
    on_action: &WidgetActionCb,
) -> GtkBox {
    let mut classes = vec!["flash-widget-card"];
    if card.status_kind == "live" {
        classes.push("live");
    } else if card.status_kind == "urgent" {
        classes.push("urgent");
    }
    let frame = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6) // WidgetMetrics.tightGap
        .hexpand(true)
        .css_classes(classes)
        .build();

    // Header: eyebrow + status pill + optional shortcut keycap
    let head = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .valign(Align::Center)
        .build();
    head.append(
        &Label::builder()
            .label(card_eyebrow(&card.kind))
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-widget-eyebrow"])
            .build(),
    );
    if !card.badge.is_empty() {
        let mut b_classes = vec!["flash-widget-badge"];
        match card.status_kind.as_str() {
            "live" => b_classes.push("live"),
            "urgent" => b_classes.push("urgent"),
            "done" => b_classes.push("done"),
            _ => {}
        }
        head.append(
            &Label::builder()
                .label(&card.badge)
                .css_classes(b_classes)
                .build(),
        );
    }
    if show_keycap && card.slot > 0 {
        head.append(
            &Label::builder()
                .label(format!("{}", card.slot))
                .css_classes(["flash-widget-keycap"])
                .build(),
        );
    }
    frame.append(&head);

    // Body specialized per widget kind
    let body = match card.id.as_str() {
        "system_monitor" => build_monitor_body(card),
        "weather" => build_weather_body(card),
        "world_clock" => build_world_clock_body(card),
        "focus_timer" => build_timer_body(card, interactive, on_action),
        "pinned_notes" => build_notes_body(card, interactive, on_action),
        "next_event" => build_event_body(card, interactive, on_action),
        "now_playing" => build_media_body(card, interactive, on_action),
        "clipboard_quick" => build_clip_body(card, interactive, on_action),
        _ => build_generic_body(card, interactive, on_action),
    };
    frame.append(&body);

    if interactive && !card.action_id.is_empty() {
        let click = gtk4::GestureClick::new();
        let cb = on_action.clone();
        let act = card.action_id.clone();
        let tgt = card.action_target.clone();
        click.connect_released(move |_, _, _, _| cb(act.clone(), tgt.clone()));
        frame.add_controller(click);
    }
    frame
}

fn build_monitor_body(card: &WidgetCardDto) -> GtkBox {
    let sampled = card
        .payload
        .get("sampled")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    if !sampled {
        return text_body(&card.title, &card.subtitle);
    }
    let cpu = card
        .payload
        .get("cpu_percent")
        .and_then(JsonValue::as_i64)
        .unwrap_or(0)
        .clamp(0, 100);
    let ram = card
        .payload
        .get("ram_percent")
        .and_then(JsonValue::as_i64)
        .unwrap_or(0)
        .clamp(0, 100);
    let bat = card
        .payload
        .get("battery_percent")
        .and_then(JsonValue::as_i64);
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(10)
        .halign(Align::Start)
        .valign(Align::Center)
        .build();
    row.append(&ring_gauge("CPU", cpu));
    row.append(&ring_gauge("RAM", ram));
    if let Some(b) = bat {
        row.append(&ring_gauge("BAT", b.clamp(0, 100)));
    }
    row
}

fn ring_gauge(label: &str, pct: i64) -> GtkBox {
    let col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .halign(Align::Center)
        .build();
    let area = DrawingArea::builder()
        .width_request(RING_SZ)
        .height_request(RING_SZ)
        .build();
    let frac = (pct as f64 / 100.0).clamp(0.0, 1.0);
    area.set_draw_func(move |_, cr, w, h| {
        let p = theme::current_palette();
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let r = (w.min(h) as f64 - RING_STROKE) * 0.5;
        cr.new_path();
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        cr.set_line_width(RING_STROKE);
        crate::icons::set_rgba(
            cr,
            if p.dark {
                p.highlight
            } else {
                p.stroke_divider
            },
            if p.dark { 0.12 } else { 0.9 },
        );
        let _ = cr.stroke();
        if frac > 0.01 {
            let color = if pct >= 85 {
                p.status_danger
            } else if pct >= 70 {
                p.status_warning
            } else {
                p.status_success
            };
            cr.new_path();
            cr.arc(cx, cy, r, -FRAC_PI_2, -FRAC_PI_2 + frac * 2.0 * PI);
            cr.set_line_width(RING_STROKE);
            cr.set_line_cap(LineCap::Round);
            crate::icons::set_rgba(cr, color, 1.0);
            let _ = cr.stroke();
        }
    });
    col.append(&area);
    col.append(
        &Label::builder()
            .label(format!("{label} {pct}%"))
            .css_classes(["flash-widget-micro"])
            .build(),
    );
    col
}

fn build_weather_body(card: &WidgetCardDto) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    let temp = card.payload.get("temp").and_then(JsonValue::as_f64);
    let unit = card
        .payload
        .get("unit")
        .and_then(JsonValue::as_str)
        .unwrap_or("c");
    if let Some(t) = temp {
        let hi = card.payload.get("high").and_then(JsonValue::as_f64);
        let lo = card.payload.get("low").and_then(JsonValue::as_f64);
        row.append(
            &Label::builder()
                .label(format!("{:.0}\u{00B0}", t))
                .css_classes(["flash-widget-hero"])
                .build(),
        );
        let sub_text = match (hi, lo) {
            (Some(h), Some(l)) => format!(
                "{} \u{00B7} H:{h:.0}\u{00B0} L:{l:.0}\u{00B0}",
                unit.to_uppercase()
            ),
            _ => card.subtitle.clone(),
        };
        row.append(&text_body(&card.title, &sub_text));
    } else {
        row.append(&text_body(&card.title, &card.subtitle));
    }
    row
}

fn build_world_clock_body(card: &WidgetCardDto) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(10)
        .valign(Align::Center)
        .build();
    if let Some(cities) = card.payload.get("cities").and_then(JsonValue::as_array)
        && !cities.is_empty()
    {
        for c in cities.iter().take(3) {
            let code = c.get("code").and_then(JsonValue::as_str).unwrap_or("--");
            let time = c.get("time").and_then(JsonValue::as_str).unwrap_or("--:--");
            let working = c
                .get("working_hours")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let col = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(2)
                .build();
            let top = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(4)
                .valign(Align::Center)
                .build();
            let dot = DrawingArea::builder()
                .width_request(DOT_SZ)
                .height_request(DOT_SZ)
                .build();
            dot.set_draw_func(move |_, cr, w, h| {
                let p = theme::current_palette();
                let rgb = if working {
                    p.status_success
                } else {
                    p.text_tertiary
                };
                crate::icons::circle_path(
                    cr,
                    w as f64 * 0.5,
                    h as f64 * 0.5,
                    w.min(h) as f64 * 0.5,
                );
                crate::icons::set_rgba(cr, rgb, 1.0);
                let _ = cr.fill();
            });
            top.append(&dot);
            top.append(
                &Label::builder()
                    .label(code)
                    .css_classes(["flash-widget-micro"])
                    .build(),
            );
            col.append(&top);
            col.append(
                &Label::builder()
                    .label(time)
                    .css_classes(["flash-widget-title"])
                    .build(),
            );
            row.append(&col);
        }
        return row;
    }
    text_body(&card.title, &card.subtitle)
}

fn build_timer_body(card: &WidgetCardDto, interactive: bool, on_action: &WidgetActionCb) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4)
        .build();
    let state = card
        .payload
        .get("state")
        .and_then(JsonValue::as_str)
        .unwrap_or("idle");
    if state != "idle" {
        wrap.append(&text_body(&card.title, &card.subtitle));
    }
    let pills = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4)
        .build();
    for act in card.actions.iter().take(4) {
        pills.append(&inline_pill(act, interactive, on_action));
    }
    wrap.append(&pills);
    wrap
}

fn build_notes_body(card: &WidgetCardDto, interactive: bool, on_action: &WidgetActionCb) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(3)
        .build();
    if let Some(tasks) = card.payload.get("tasks").and_then(JsonValue::as_array)
        && !tasks.is_empty()
    {
        for task in tasks.iter().take(2) {
            let title = task.get("title").and_then(JsonValue::as_str).unwrap_or("");
            let done = task
                .get("completed")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let id = task.get("id").and_then(JsonValue::as_str).unwrap_or("");
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(6)
                .build();
            let mark = if done { "\u{2611}" } else { "\u{2610}" };
            if interactive && !id.is_empty() {
                let btn = Button::builder()
                    .label(format!("{mark} {title}"))
                    .halign(Align::Start)
                    .css_classes(["flash-widget-inline-pill"])
                    .build();
                let cb = on_action.clone();
                let tid = id.to_owned();
                btn.connect_clicked(move |_| cb("toggle_task".to_owned(), tid.clone()));
                row.append(&btn);
            } else {
                row.append(
                    &Label::builder()
                        .label(format!("{mark} {title}"))
                        .xalign(0.0)
                        .ellipsize(pango::EllipsizeMode::End)
                        .css_classes(["flash-widget-micro"])
                        .build(),
                );
            }
            wrap.append(&row);
        }
        return wrap;
    }
    text_body(&card.title, &card.subtitle)
}

fn build_event_body(card: &WidgetCardDto, interactive: bool, on_action: &WidgetActionCb) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    row.append(
        &GtkBox::builder()
            .vexpand(true)
            .css_classes(["flash-widget-accent-bar"])
            .build(),
    );
    let txt = text_body(&card.title, &card.subtitle);
    txt.set_hexpand(true);
    row.append(&txt);
    if let Some(act) = card.actions.iter().find(|a| a.id == "join_meeting") {
        row.append(&inline_pill(act, interactive, on_action));
    }
    row
}

fn build_media_body(card: &WidgetCardDto, interactive: bool, on_action: &WidgetActionCb) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    let txt = text_body(&card.title, &card.subtitle);
    txt.set_hexpand(true);
    row.append(&txt);
    if let Some(act) = card.actions.iter().find(|a| a.id == "media_toggle") {
        row.append(&inline_pill(act, interactive, on_action));
    }
    row
}

fn build_clip_body(card: &WidgetCardDto, interactive: bool, on_action: &WidgetActionCb) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    let txt = text_body(&card.title, &card.subtitle);
    txt.set_hexpand(true);
    row.append(&txt);
    if let Some(act) = card.actions.first() {
        row.append(&inline_pill(act, interactive, on_action));
    }
    row
}

fn build_generic_body(
    card: &WidgetCardDto,
    interactive: bool,
    on_action: &WidgetActionCb,
) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    let txt = text_body(&card.title, &card.subtitle);
    txt.set_hexpand(true);
    row.append(&txt);
    if let Some(act) = card.actions.first() {
        row.append(&inline_pill(act, interactive, on_action));
    }
    row
}

fn text_body(title: &str, subtitle: &str) -> GtkBox {
    let col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2) // WidgetMetrics.titleSubtitleGap
        .valign(Align::Center)
        .build();
    col.append(
        &Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-widget-title"])
            .build(),
    );
    col.append(
        &Label::builder()
            .label(subtitle)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-widget-subtitle"])
            .build(),
    );
    col
}

fn inline_pill(
    act: &WidgetInlineActionDto,
    interactive: bool,
    on_action: &WidgetActionCb,
) -> Button {
    let btn = Button::builder()
        .label(&act.label)
        .can_focus(false)
        .sensitive(interactive)
        .valign(Align::Center)
        .css_classes(if act.style == "primary" {
            vec!["flash-widget-inline-pill", "primary"]
        } else {
            vec!["flash-widget-inline-pill"]
        })
        .build();
    if interactive {
        let cb = on_action.clone();
        let id = act.id.clone();
        let tgt = act.target.clone();
        btn.connect_clicked(move |_| cb(id.clone(), tgt.clone()));
    }
    btn
}

fn card_eyebrow(kind: &str) -> &'static str {
    match kind {
        "now_playing" => "NOW PLAYING",
        "next_event" => "UP NEXT",
        "pinned_notes" => "NOTES & TASKS",
        "weather" => "WEATHER",
        "system_monitor" => "SYSTEM MONITOR",
        "world_clock" => "WORLD CLOCK",
        "focus_timer" => "FOCUS TIMER",
        "clipboard_quick" => "CLIPBOARD",
        _ => "PLUGIN",
    }
}

fn clear_box(b: &GtkBox) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}
