//! Active Widgets Board for Settings > Widgets, matching `WidgetsBoardComponents.swift`:
//! slot pill (`#1`–`#9`), live caption, `S · M · W` size toggle pills, per-widget Configure
//! popover, Up/Down reorder buttons, and Remove button.

use std::collections::BTreeMap;
use std::rc::Rc;

use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Image, Label, MenuButton, Orientation, Popover};
use serde_json::{Value as JsonValue, json};

use crate::settings::{SettingsContext, css, icons, kit};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WidgetCategory {
    Essentials,
    LiveInfo,
    Utilities,
}

impl WidgetCategory {
    pub(super) const ALL: &[Self] = &[Self::Essentials, Self::LiveInfo, Self::Utilities];

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Essentials => "Essentials",
            Self::LiveInfo => "Live Info",
            Self::Utilities => "Utilities",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct WidgetDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub category: WidgetCategory,
    pub default_size: &'static str,
    pub configurable: bool,
}

/// Exact 8 built-in widgets matching `ThemeStudioModel.allWidgetDescriptors`.
pub(super) const ALL_WIDGETS: &[WidgetDescriptor] = &[
    WidgetDescriptor {
        id: "now_playing",
        title: "Now Playing",
        subtitle: "Live album art, playback controls & progress",
        category: WidgetCategory::Essentials,
        default_size: "medium",
        configurable: false,
    },
    WidgetDescriptor {
        id: "next_event",
        title: "Up Next",
        subtitle: "Meeting countdown & 1-click Join",
        category: WidgetCategory::Essentials,
        default_size: "medium",
        configurable: false,
    },
    WidgetDescriptor {
        id: "pinned_notes",
        title: "Notes & Tasks",
        subtitle: "Pinned note excerpt, checkable tasks & quick capture",
        category: WidgetCategory::Essentials,
        default_size: "medium",
        configurable: true,
    },
    WidgetDescriptor {
        id: "weather",
        title: "Weather",
        subtitle: "Opt-in Open-Meteo current temp, Hi/Lo & hourly strip",
        category: WidgetCategory::LiveInfo,
        default_size: "medium",
        configurable: true,
    },
    WidgetDescriptor {
        id: "system_monitor",
        title: "System Monitor",
        subtitle: "CPU, RAM & Battery/SSD micro-ring gauges",
        category: WidgetCategory::LiveInfo,
        default_size: "medium",
        configurable: true,
    },
    WidgetDescriptor {
        id: "world_clock",
        title: "World Clock",
        subtitle: "Multi-city tabular clocks & working-hours dots",
        category: WidgetCategory::LiveInfo,
        default_size: "medium",
        configurable: true,
    },
    WidgetDescriptor {
        id: "focus_timer",
        title: "Focus Timer",
        subtitle: "1-click Pomodoro presets & live countdown",
        category: WidgetCategory::Utilities,
        default_size: "compact",
        configurable: true,
    },
    WidgetDescriptor {
        id: "clipboard_quick",
        title: "Recent Clipboard",
        subtitle: "Latest non-sensitive clip with 1-click Copy",
        category: WidgetCategory::Utilities,
        default_size: "compact",
        configurable: false,
    },
];

const RETIRED_WIDGET_IDS: &[&str] = &["ai_sessions"];

fn strip_retired_widgets(order: Vec<String>) -> Vec<String> {
    order
        .into_iter()
        .filter(|id| !RETIRED_WIDGET_IDS.contains(&id.as_str()))
        .collect()
}

pub(super) struct WidgetsModel {
    pub enabled: bool,
    pub layout: String,
    pub shortcut_display: String,
    pub order: Vec<String>,
    pub plugin_slots: Vec<String>,
    pub sizes: BTreeMap<String, String>,
    pub config: JsonValue,
    pub cards_json: Vec<JsonValue>,
}

impl WidgetsModel {
    pub(super) fn load(ctx: &SettingsContext) -> Self {
        let mut m = Self {
            enabled: false,
            layout: "strip".to_owned(),
            shortcut_display: "on_modifier".to_owned(),
            order: vec![
                "next_event".to_owned(),
                "now_playing".to_owned(),
                "pinned_notes".to_owned(),
            ],
            plugin_slots: Vec::new(),
            sizes: BTreeMap::new(),
            config: json!({}),
            cards_json: Vec::new(),
        };
        if let Ok(raw) = ctx.core.studio_state_json()
            && let Ok(val) = serde_json::from_str::<JsonValue>(&raw)
            && let Some(w) = val.get("widgets")
        {
            m.enabled = w
                .get("enabled")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            m.layout = w
                .get("layout")
                .and_then(JsonValue::as_str)
                .unwrap_or("strip")
                .to_owned();
            m.shortcut_display = w
                .get("shortcut_display")
                .and_then(JsonValue::as_str)
                .unwrap_or("on_modifier")
                .to_owned();
            if let Some(arr) = w.get("order").and_then(JsonValue::as_array) {
                m.order = strip_retired_widgets(
                    arr.iter()
                        .filter_map(JsonValue::as_str)
                        .map(str::to_owned)
                        .collect(),
                );
            }
            if let Some(arr) = w.get("plugin_slots").and_then(JsonValue::as_array) {
                m.plugin_slots = arr
                    .iter()
                    .filter_map(JsonValue::as_str)
                    .map(str::to_owned)
                    .collect();
            }
            if let Some(map) = w.get("sizes").and_then(JsonValue::as_object) {
                for (k, v) in map {
                    if let Some(s) = v.as_str() {
                        m.sizes.insert(k.clone(), s.to_owned());
                    }
                }
            }
            if let Some(cfg) = w.get("config") {
                m.config = cfg.clone();
            }
            if let Some(cards) = w.get("cards").and_then(JsonValue::as_array) {
                m.cards_json = cards.clone();
            }
        }
        m
    }

    pub(super) fn active_slot_ids(&self) -> Vec<String> {
        let mut ids = self.order.clone();
        for pid in &self.plugin_slots {
            if ids.len() >= 9 {
                break;
            }
            ids.push(format!("plugin:{pid}"));
        }
        ids.truncate(9);
        ids
    }

    pub(super) fn resolved_size(&self, id: &str) -> String {
        if let Some(s) = self.sizes.get(id)
            && !s.is_empty()
        {
            return s.clone();
        }
        if let Some(desc) = ALL_WIDGETS.iter().find(|d| d.id == id) {
            return desc.default_size.to_owned();
        }
        "compact".to_owned()
    }

    pub(super) fn is_enabled(&self, id: &str) -> bool {
        if let Some(pid) = id.strip_prefix("plugin:") {
            self.plugin_slots.iter().any(|p| p == pid)
        } else {
            self.order.iter().any(|o| o == id)
        }
    }
}

pub(super) fn send_widgets_cmd(
    ctx: &Rc<SettingsContext>,
    cmd: JsonValue,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    match ctx.core.studio_command_json(&cmd.to_string()) {
        Ok(_) => {
            set_error(None);
            ctx.rebuild_current_page();
        }
        Err(e) => set_error(Some(e.to_string())),
    }
}

pub(super) fn build_board_section(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    plugin_names: &BTreeMap<String, String>,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let (sec, card) = kit::section("Active Widgets");
    let active_ids = model.active_slot_ids();
    let list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6) // WidgetMetrics.tightGap
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_top(css::CARD_COMPACT_PAD_V as i32)
        .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
        .build();

    if active_ids.is_empty() {
        list.append(&kit::note_muted(
            "No active widgets yet. Add any widget from the gallery below.",
        ));
    } else {
        let pal = theme::current_palette();
        for (idx, widget_id) in active_ids.iter().enumerate() {
            let desc = ALL_WIDGETS.iter().find(|d| d.id == widget_id);
            let title = if let Some(d) = desc {
                d.title.to_owned()
            } else {
                let pid = widget_id.strip_prefix("plugin:").unwrap_or(widget_id);
                plugin_names
                    .get(pid)
                    .cloned()
                    .unwrap_or_else(|| pid.to_owned())
            };
            let fallback_sub = desc.map_or("Installed plugin slot", |d| d.subtitle);
            let sub = model
                .cards_json
                .iter()
                .find(|c| c.get("id").and_then(JsonValue::as_str) == Some(widget_id))
                .and_then(|c| c.get("subtitle").and_then(JsonValue::as_str))
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback_sub);

            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .valign(Align::Center)
                .css_classes(["flash-widget-board-row"])
                .build();

            row.append(
                &Label::builder()
                    .label(format!("#{}", idx + 1))
                    .css_classes(["flash-widget-keycap"])
                    .build(),
            );

            let text_col = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(2)
                .hexpand(true)
                .build();
            text_col.append(
                &Label::builder()
                    .label(&title)
                    .xalign(0.0)
                    .ellipsize(pango::EllipsizeMode::End)
                    .css_classes(["flash-settings-row-title"])
                    .build(),
            );
            text_col.append(
                &Label::builder()
                    .label(sub)
                    .xalign(0.0)
                    .ellipsize(pango::EllipsizeMode::End)
                    .css_classes(["flash-settings-row-desc"])
                    .build(),
            );
            row.append(&text_col);

            // Inline S / M / W size pills (`WidgetMetrics.sizePillWidth/Height`)
            row.append(&size_pills(
                ctx,
                widget_id,
                &model.resolved_size(widget_id),
                set_error,
            ));

            if desc.is_some_and(|d| d.configurable) {
                row.append(&config_button(ctx, model, widget_id, &title, set_error));
            }

            let up_btn = icon_btn("chevron-up", "Move Up", pal.text_secondary);
            up_btn.set_sensitive(can_move(model, widget_id, true));
            {
                let ctx_u = ctx.clone();
                let err_u = set_error.clone();
                let order = model.order.clone();
                let slots = model.plugin_slots.clone();
                let wid = widget_id.clone();
                up_btn.connect_clicked(move |_| {
                    move_widget(&ctx_u, &order, &slots, &wid, true, &err_u);
                });
            }
            let down_btn = icon_btn("chevron-down", "Move Down", pal.text_secondary);
            down_btn.set_sensitive(can_move(model, widget_id, false));
            {
                let ctx_d = ctx.clone();
                let err_d = set_error.clone();
                let order = model.order.clone();
                let slots = model.plugin_slots.clone();
                let wid = widget_id.clone();
                down_btn.connect_clicked(move |_| {
                    move_widget(&ctx_d, &order, &slots, &wid, false, &err_d);
                });
            }
            let rm_btn = icon_btn("minus-circle", "Remove", pal.text_tertiary);
            {
                let ctx_r = ctx.clone();
                let err_r = set_error.clone();
                let order = model.order.clone();
                let slots = model.plugin_slots.clone();
                let wid = widget_id.clone();
                rm_btn.connect_clicked(move |_| {
                    let mut next_order = order.clone();
                    let mut next_slots = slots.clone();
                    if let Some(pid) = wid.strip_prefix("plugin:") {
                        next_slots.retain(|p| p != pid);
                    } else {
                        next_order.retain(|o| o != &wid);
                    }
                    send_widgets_cmd(
                        &ctx_r,
                        json!({
                            "op": "widgets_set_order",
                            "order": next_order,
                            "plugin_slots": next_slots
                        }),
                        &err_r,
                    );
                });
            }
            row.append(&up_btn);
            row.append(&down_btn);
            row.append(&rm_btn);
            list.append(&row);
        }
    }

    card.append(&list);
    let foot = kit::note_muted(
        "Use arrows to reorder slots 1\u{2013}9. Pick S, M, or W to shape your Bento grid.",
    );
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    sec.append(&foot);
    sec
}

fn size_pills(
    ctx: &Rc<SettingsContext>,
    widget_id: &str,
    selected: &str,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4) // WidgetMetrics.microGap
        .valign(Align::Center)
        .css_classes(["flash-widget-size-group"])
        .build();
    for &(wire, lbl) in &[("compact", "S"), ("medium", "M"), ("wide", "W")] {
        let btn = Button::builder()
            .label(lbl)
            .tooltip_text(format!("Set size to {wire}"))
            .css_classes(if wire == selected {
                vec!["flash-widget-size-pill", "active"]
            } else {
                vec!["flash-widget-size-pill"]
            })
            .build();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let wid = widget_id.to_owned();
        btn.connect_clicked(move |_| {
            send_widgets_cmd(
                &ctx_c,
                json!({ "op": "widgets_set_size", "id": wid, "size": wire }),
                &err_c,
            );
        });
        wrap.append(&btn);
    }
    wrap
}

fn config_button(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    widget_id: &str,
    title: &str,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> MenuButton {
    let pop = Popover::builder()
        .has_arrow(true)
        .css_classes(["flash-settings-popover"])
        .build();
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .width_request(256) // WidgetMetrics.popoverWidth (272) minus padding
        .margin_start(8)
        .margin_end(8)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    body.append(
        &Label::builder()
            .label(format!("{title} Settings"))
            .xalign(0.0)
            .css_classes(["flash-settings-row-title"])
            .build(),
    );

    let cfg = model
        .config
        .get(widget_id)
        .cloned()
        .unwrap_or_else(|| json!({}));
    match widget_id {
        "weather" => {
            let city = cfg.get("city").and_then(JsonValue::as_str).unwrap_or("");
            let unit = cfg.get("unit").and_then(JsonValue::as_str).unwrap_or("c");
            let city_ed = kit::entry("e.g. Istanbul, London, Tokyo", city, 0);
            let unit_ref = Rc::new(std::cell::RefCell::new(unit.to_owned()));
            let seg = kit::segmented_control(&[("c", "\u{00B0}C"), ("f", "\u{00B0}F")], unit, {
                let u = unit_ref.clone();
                move |v| *u.borrow_mut() = v
            });
            body.append(&kit::note_muted("City (used for opt-in Open-Meteo lookup)"));
            body.append(&city_ed);
            body.append(&seg);
            let ctx_s = ctx.clone();
            let err_s = set_error.clone();
            let pop_s = pop.clone();
            body.append(&kit::primary_button("Save City", move || {
                pop_s.popdown();
                send_widgets_cmd(
                    &ctx_s,
                    json!({
                        "op": "widgets_set_config",
                        "id": "weather",
                        "config": {
                            "city": city_ed.text().trim(),
                            "unit": unit_ref.borrow().as_str(),
                        }
                    }),
                    &err_s,
                );
            }));
        }
        "world_clock" => {
            let preset = cfg
                .get("preset")
                .and_then(JsonValue::as_str)
                .unwrap_or("global_remote");
            let hour_12 = cfg
                .get("hour_12")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let ctx_p = ctx.clone();
            let err_p = set_error.clone();
            body.append(&kit::segmented_control(
                &[
                    ("global_remote", "Global"),
                    ("europe_us", "EU+US"),
                    ("istanbul_apac", "APAC"),
                ],
                preset,
                move |val| {
                    send_widgets_cmd(
                        &ctx_p,
                        json!({
                            "op": "widgets_set_config",
                            "id": "world_clock",
                            "config": { "preset": val, "hour_12": hour_12 }
                        }),
                        &err_p,
                    );
                },
            ));
            let ctx_h = ctx.clone();
            let err_h = set_error.clone();
            let preset_o = preset.to_owned();
            let sw = kit::switch(hour_12, move |on| {
                send_widgets_cmd(
                    &ctx_h,
                    json!({
                        "op": "widgets_set_config",
                        "id": "world_clock",
                        "config": { "preset": preset_o, "hour_12": on }
                    }),
                    &err_h,
                );
            });
            body.append(&kit::row("12-Hour Clock", Some("Show AM/PM"), true, &sw));
        }
        "focus_timer" => {
            let secs = cfg
                .get("default_preset_secs")
                .and_then(JsonValue::as_i64)
                .unwrap_or(1500);
            body.append(&kit::note_muted("Default Quick-Start Preset"));
            let ctx_t = ctx.clone();
            let err_t = set_error.clone();
            body.append(&kit::segmented_control(
                &[
                    ("300", "5m"),
                    ("900", "15m"),
                    ("1500", "25m"),
                    ("2700", "45m"),
                ],
                &secs.to_string(),
                move |val| {
                    if let Ok(n) = val.parse::<i64>() {
                        send_widgets_cmd(
                            &ctx_t,
                            json!({
                                "op": "widgets_set_config",
                                "id": "focus_timer",
                                "config": { "default_preset_secs": n }
                            }),
                            &err_t,
                        );
                    }
                },
            ));
        }
        "pinned_notes" => {
            let mode = cfg
                .get("mode")
                .and_then(JsonValue::as_str)
                .unwrap_or("auto");
            body.append(&kit::note_muted("Display Mode"));
            let ctx_n = ctx.clone();
            let err_n = set_error.clone();
            body.append(&kit::segmented_control(
                &[("auto", "Auto"), ("notes", "Notes"), ("tasks", "Tasks")],
                mode,
                move |val| {
                    send_widgets_cmd(
                        &ctx_n,
                        json!({
                            "op": "widgets_set_config",
                            "id": "pinned_notes",
                            "config": { "mode": val }
                        }),
                        &err_n,
                    );
                },
            ));
        }
        "system_monitor" => {
            let style = cfg
                .get("style")
                .and_then(JsonValue::as_str)
                .unwrap_or("sparkline");
            body.append(&kit::note_muted("Visualization Style"));
            let ctx_m = ctx.clone();
            let err_m = set_error.clone();
            body.append(&kit::segmented_control(
                &[("sparkline", "Sparkline"), ("rings", "Rings")],
                style,
                move |val| {
                    send_widgets_cmd(
                        &ctx_m,
                        json!({
                            "op": "widgets_set_config",
                            "id": "system_monitor",
                            "config": { "style": val }
                        }),
                        &err_m,
                    );
                },
            ));
        }
        _ => {}
    }

    pop.set_child(Some(&body));
    MenuButton::builder()
        .label("Configure")
        .tooltip_text(format!("Configure {title}"))
        .popover(&pop)
        .valign(Align::Center)
        .css_classes(["flash-settings-dropdown-btn", "pill"])
        .build()
}

fn can_move(model: &WidgetsModel, widget_id: &str, up: bool) -> bool {
    if let Some(pid) = widget_id.strip_prefix("plugin:") {
        let Some(idx) = model.plugin_slots.iter().position(|p| p == pid) else {
            return false;
        };
        if up {
            idx > 0
        } else {
            idx + 1 < model.plugin_slots.len()
        }
    } else {
        let Some(idx) = model.order.iter().position(|o| o == widget_id) else {
            return false;
        };
        if up {
            idx > 0
        } else {
            idx + 1 < model.order.len()
        }
    }
}

fn move_widget(
    ctx: &Rc<SettingsContext>,
    order: &[String],
    slots: &[String],
    widget_id: &str,
    up: bool,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    let mut next_order = order.to_vec();
    let mut next_slots = slots.to_vec();
    if let Some(pid) = widget_id.strip_prefix("plugin:") {
        let Some(idx) = next_slots.iter().position(|p| p == pid) else {
            return;
        };
        let target = if up { idx.saturating_sub(1) } else { idx + 1 };
        if target >= next_slots.len() || target == idx {
            return;
        }
        next_slots.swap(idx, target);
    } else {
        let Some(idx) = next_order.iter().position(|o| o == widget_id) else {
            return;
        };
        let target = if up { idx.saturating_sub(1) } else { idx + 1 };
        if target >= next_order.len() || target == idx {
            return;
        }
        next_order.swap(idx, target);
    }
    send_widgets_cmd(
        ctx,
        json!({ "op": "widgets_set_order", "order": next_order, "plugin_slots": next_slots }),
        set_error,
    );
}

fn icon_btn(glyph: &str, tooltip: &str, color_rgb: u32) -> Button {
    let btn = Button::builder()
        .tooltip_text(tooltip)
        .css_classes(["flash-settings-pin-btn"])
        .build();
    let img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .build();
    if let Some(tex) = icons::ui_glyph_texture(glyph, color_rgb, 1.0, 12) {
        img.set_paintable(Some(&tex));
    }
    btn.set_child(Some(&img));
    btn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_retired_ai_sessions_widget_from_saved_order() {
        let saved = vec![
            "next_event".to_owned(),
            "ai_sessions".to_owned(),
            "now_playing".to_owned(),
        ];
        assert_eq!(
            strip_retired_widgets(saved),
            vec!["next_event".to_owned(), "now_playing".to_owned()]
        );
        assert!(ALL_WIDGETS.iter().all(|w| w.id != "ai_sessions"));
    }
}
