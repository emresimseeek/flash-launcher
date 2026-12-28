//! Settings > Widgets page matching `WidgetsSettingsPage.swift`:
//! Live Launcher Canvas preview, Display & Shortcuts controls, Active Widgets Board, 2-column
//! Visual Widget Gallery, plus Linux System Monitor / Audio / Desktop Tools sections below.

use std::collections::BTreeMap;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, Overlay, Widget};
use serde_json::{Value as JsonValue, json};

use super::widgets_board::{ALL_WIDGETS, WidgetsModel, build_board_section, send_widgets_cmd};
use super::widgets_gallery::append_gallery_sections;
use crate::plugins_ui::decoders::decode_plugins;
use crate::settings::{SettingsContext, css, kit};
use crate::system::widgets_strip::{WidgetActionCb, WidgetCardDto, build_surface};
use crate::tray;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let set_error: Rc<dyn Fn(Option<String>)> = {
        let slot = error_slot.clone();
        Rc::new(move |msg: Option<String>| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some(m) = msg {
                slot.append(&kit::note_error(&m));
            }
        })
    };

    let model = WidgetsModel::load(ctx);
    let installed_plugins = ctx
        .core
        .plugin_list()
        .ok()
        .map(|raw| decode_plugins(&raw))
        .unwrap_or_default();
    let plugin_names: BTreeMap<String, String> = installed_plugins
        .iter()
        .map(|p| (p.id.clone(), p.display_name().to_owned()))
        .collect();

    // 1. Live Launcher Canvas Preview
    stack.append(&build_live_canvas(ctx, &model, &set_error));

    // 2. Display & Shortcuts controls
    stack.append(&build_display_controls(ctx, &model, &set_error));

    // 3. Active Widgets Board
    stack.append(&build_board_section(ctx, &model, &plugin_names, &set_error));

    // 4. Visual Widget Gallery (Essentials, Live Info, Utilities, Installed Plugins)
    append_gallery_sections(&stack, ctx, &model, &installed_plugins, &set_error);

    // 5. System Monitor & Audio (existing Linux controls kept in a fitting place)
    let (sys_sec, sys_card) = kit::section("System Monitor & Audio");
    {
        let data_dir = ctx.core.data_dir().to_path_buf();
        let initial = tray::is_monitor_enabled_in(&data_dir);
        let err_c = set_error.clone();
        let sw = kit::switch(initial, move |on| {
            if let Err(e) = tray::set_monitor_enabled(&data_dir, on) {
                err_c(Some(e));
            } else {
                crate::panel::with_app_state(move |st| {
                    st.set_tray_monitor_enabled(on);
                });
            }
        });
        kit::card_row(
            &sys_card,
            "Show live values in tray",
            Some("Updates the StatusNotifierItem tooltip and menu every 2 seconds while enabled"),
            true,
            &sw,
        );
    }
    {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .css_classes(["flash-settings-row"])
            .build();
        row.append(&kit::note_muted(
            "StatusNotifierItem trays (such as Waybar) cannot render wide text labels beside an icon, so live CPU/RAM/network values appear in the tooltip and menu. Idle cost is zero when turned off.",
        ));
        sys_card.append(&row);
    }
    {
        let mixer_btn = kit::button("Open Mixer", || {
            crate::panel::with_app_state(|st| st.open_audio_mixer(false));
        });
        kit::card_row(
            &sys_card,
            "Audio Mixer",
            Some("Per-device and per-app PipeWire volume and mute control"),
            false,
            &mixer_btn,
        );
    }
    {
        let bt_btn = kit::button("Open HUD", || {
            crate::panel::with_app_state(|st| st.open_bluetooth_hud(false));
        });
        kit::card_row(
            &sys_card,
            "Bluetooth Battery HUD",
            Some("Quick-connect and battery levels from BlueZ"),
            false,
            &bt_btn,
        );
    }
    stack.append(&sys_sec);

    // 6. Desktop Tools (Game Mode Guard, overlays, launchers)
    crate::tools::settings::build_tools_sections(&stack, ctx, &set_error);

    stack.append(&error_slot);
    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn build_live_canvas(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let (sec, card) = kit::section("Live Launcher Canvas");
    let overlay = Overlay::builder().hexpand(true).build();
    let shell = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_top(css::CARD_COMPACT_PAD_V as i32)
        .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
        .css_classes(if model.enabled {
            vec!["flash-widget-canvas"]
        } else {
            vec!["flash-widget-canvas", "flash-widget-canvas-dim"]
        })
        .build();

    let search = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .css_classes(["flash-widget-canvas-search"])
        .build();
    search.append(
        &Label::builder()
            .label("Search Flash\u{2026}")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-settings-row-desc"])
            .build(),
    );
    search.append(
        &Label::builder()
            .label("Clipboard \u{21E5}")
            .css_classes(["flash-widget-micro"])
            .build(),
    );
    shell.append(&search);

    let preview_cards = if model.enabled && !model.cards_json.is_empty() {
        model
            .cards_json
            .iter()
            .map(dto_from_card_json)
            .collect::<Vec<_>>()
    } else {
        synthetic_preview_cards(model)
    };
    let noop: WidgetActionCb = Rc::new(|_, _| {});
    let surface = build_surface(
        &preview_cards,
        &model.layout,
        model.shortcut_display == "always",
        0,
        false,
        &noop,
    );
    surface.add_css_class("flash-widget-strip");
    surface.add_css_class("preview");
    shell.append(&surface);
    overlay.set_child(Some(&shell));

    if !model.enabled {
        let btn = gtk4::Button::builder()
            .label("Enable Root Search Widgets")
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-widget-canvas-overlay"])
            .build();
        let ctx_e = ctx.clone();
        let err_e = set_error.clone();
        btn.connect_clicked(move |_| {
            send_widgets_cmd(
                &ctx_e,
                json!({ "op": "widgets_set_enabled", "enabled": true }),
                &err_e,
            );
        });
        overlay.add_overlay(&btn);
        overlay.set_measure_overlay(&btn, false);
    }

    card.append(&overlay);
    let foot = kit::note_muted(if model.enabled {
        "Changes to layout, widget order, sizes, and configuration reflect instantaneously."
    } else {
        "Strictly opt-in: 0 px layout overhead and 0 background CPU while disabled."
    });
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    sec.append(&foot);
    sec
}

fn build_display_controls(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let (sec, card) = kit::section("Display & Shortcuts");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(model.enabled, move |on| {
            send_widgets_cmd(
                &ctx_c,
                json!({ "op": "widgets_set_enabled", "enabled": on }),
                &err_c,
            );
        });
        kit::card_row(
            &card,
            "Show Root Search Widgets",
            Some("Display live Bento cards above empty Root Search results"),
            true,
            &sw,
        );
    }
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let seg = kit::segmented_control(
            &[("strip", "Compact Strip"), ("grid", "Bento Grid")],
            &model.layout,
            move |val| {
                send_widgets_cmd(
                    &ctx_c,
                    json!({ "op": "widgets_set_layout", "layout": val }),
                    &err_c,
                );
            },
        );
        kit::card_row(
            &card,
            "Layout Style",
            Some("Single horizontal strip or balanced 2-row Bento grid"),
            true,
            &seg,
        );
    }
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let seg = kit::segmented_control(
            &[
                ("on_modifier", "Hold Ctrl+Alt"),
                ("always", "Always"),
                ("off", "Off"),
            ],
            &model.shortcut_display,
            move |val| {
                send_widgets_cmd(
                    &ctx_c,
                    json!({ "op": "widgets_set_layout", "shortcut_display": val }),
                    &err_c,
                );
            },
        );
        kit::card_row(
            &card,
            "Shortcut Keycaps",
            Some("Show 1\u{2013}9 slot overlays only while holding Ctrl+Alt, always, or off"),
            true,
            &seg,
        );
    }
    let foot = kit::note_muted(
        "Press Ctrl+Alt+1\u{2013}9 while Root Search is empty to trigger a widget directly.",
    );
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    sec.append(&foot);
    sec
}

fn dto_from_card_json(v: &JsonValue) -> WidgetCardDto {
    let snap = crate::system::widgets_strip::WidgetsSnapshotDto::from_json(
        &json!({ "enabled": true, "cards": [v] }),
    );
    snap.cards.into_iter().next().unwrap_or_default()
}

fn synthetic_preview_cards(model: &WidgetsModel) -> Vec<WidgetCardDto> {
    let mut ids = model.active_slot_ids();
    if ids.is_empty() {
        ids = vec![
            "now_playing".to_owned(),
            "next_event".to_owned(),
            "weather".to_owned(),
            "system_monitor".to_owned(),
        ];
    }
    ids.into_iter()
        .take(4)
        .enumerate()
        .map(|(i, id)| synthetic_card(&id, (i + 1) as u8))
        .collect()
}

fn synthetic_card(id: &str, slot: u8) -> WidgetCardDto {
    match id {
        "now_playing" => WidgetCardDto {
            id: id.to_owned(),
            kind: id.to_owned(),
            slot,
            title: "Midnight City".to_owned(),
            subtitle: "M83".to_owned(),
            badge: "Playing".to_owned(),
            status_kind: "live".to_owned(),
            ..Default::default()
        },
        "next_event" => WidgetCardDto {
            id: id.to_owned(),
            kind: id.to_owned(),
            slot,
            title: "Design Sync".to_owned(),
            subtitle: "15:00 \u{00B7} Work".to_owned(),
            badge: "In 12m".to_owned(),
            status_kind: "live".to_owned(),
            ..Default::default()
        },
        "weather" => WidgetCardDto {
            id: id.to_owned(),
            kind: id.to_owned(),
            slot,
            title: "Istanbul".to_owned(),
            subtitle: "Partly Cloudy".to_owned(),
            badge: "22\u{00B0}C".to_owned(),
            status_kind: "idle".to_owned(),
            payload: json!({ "city": "Istanbul", "unit": "c", "temp": 22, "high": 25, "low": 16 }),
            ..Default::default()
        },
        "system_monitor" => WidgetCardDto {
            id: id.to_owned(),
            kind: id.to_owned(),
            slot,
            title: "CPU 18%".to_owned(),
            subtitle: "RAM 62% \u{00B7} BAT 88%".to_owned(),
            badge: "18%".to_owned(),
            status_kind: "live".to_owned(),
            payload: json!({ "sampled": true, "cpu_percent": 18, "ram_percent": 62, "battery_percent": 88 }),
            ..Default::default()
        },
        other => {
            let desc = ALL_WIDGETS.iter().find(|d| d.id == other);
            WidgetCardDto {
                id: other.to_owned(),
                kind: if other.starts_with("plugin:") {
                    "plugin".to_owned()
                } else {
                    other.to_owned()
                },
                slot,
                title: desc.map_or(other, |d| d.title).to_owned(),
                subtitle: desc.map_or("Ready", |d| d.subtitle).to_owned(),
                badge: "Ready".to_owned(),
                status_kind: "idle".to_owned(),
                ..Default::default()
            }
        }
    }
}
