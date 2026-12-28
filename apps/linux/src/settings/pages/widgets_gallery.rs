//! 2-column Visual Widget Gallery for Settings > Widgets, matching `WidgetsGalleryComponents.swift`.
//! Shows miniature styled previews of all 8 built-in widgets grouped by category (`Essentials`,
//! `Live Info`, `Utilities`) plus installed plugin widget slots.

use std::rc::Rc;

use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation};
use serde_json::json;

use super::widgets_board::{
    ALL_WIDGETS, WidgetCategory, WidgetDescriptor, WidgetsModel, send_widgets_cmd,
};
use crate::plugins_ui::decoders::InstalledPluginInfo;
use crate::settings::{SettingsContext, css, kit};

/// `WidgetMetrics.galleryColumnsSpacing` = 10 pt.
const COL_SPACING: i32 = 10;

pub(super) fn append_gallery_sections(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    plugins: &[InstalledPluginInfo],
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    for &cat in WidgetCategory::ALL {
        let items: Vec<&WidgetDescriptor> =
            ALL_WIDGETS.iter().filter(|d| d.category == cat).collect();
        let (sec, card) = kit::section(cat.title());
        let grid = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(COL_SPACING)
            .margin_start(css::CARD_PAD_H as i32)
            .margin_end(css::CARD_PAD_H as i32)
            .margin_top(css::CARD_COMPACT_PAD_V as i32)
            .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
            .build();
        for pair in items.chunks(2) {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(COL_SPACING)
                .homogeneous(true)
                .hexpand(true)
                .build();
            for desc in pair {
                row.append(&gallery_card(ctx, model, desc, set_error));
            }
            if pair.len() == 1 {
                row.append(&GtkBox::new(Orientation::Horizontal, 0));
            }
            grid.append(&row);
        }
        card.append(&grid);
        stack.append(&sec);
    }

    // Installed Plugins gallery section
    let (psec, pcard) = kit::section("Installed Plugins");
    if plugins.is_empty() {
        let empty = GtkBox::builder()
            .css_classes(["flash-settings-row", "compact"])
            .build();
        empty.append(&kit::note_muted(
            "No external plugins installed yet. Install extensions from the Flash Store to add plugin widgets.",
        ));
        pcard.append(&empty);
    } else {
        let grid = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(COL_SPACING)
            .margin_start(css::CARD_PAD_H as i32)
            .margin_end(css::CARD_PAD_H as i32)
            .margin_top(css::CARD_COMPACT_PAD_V as i32)
            .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
            .build();
        for pair in plugins.chunks(2) {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(COL_SPACING)
                .homogeneous(true)
                .hexpand(true)
                .build();
            for p in pair {
                row.append(&plugin_gallery_card(ctx, model, p, set_error));
            }
            if pair.len() == 1 {
                row.append(&GtkBox::new(Orientation::Horizontal, 0));
            }
            grid.append(&row);
        }
        pcard.append(&grid);
    }
    let foot = kit::note_muted(
        "Installed plugins appear automatically and can be pinned as live Root Search widget slots.",
    );
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    psec.append(&foot);
    stack.append(&psec);
}

fn gallery_card(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    desc: &WidgetDescriptor,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let added = model.is_enabled(desc.id);
    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(8) // WidgetMetrics.innerGap
        .hexpand(true)
        .css_classes(["flash-widget-gallery-card"])
        .build();
    card.append(&mini_preview(desc));

    let bottom = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6) // WidgetMetrics.tightGap
        .valign(Align::Center)
        .build();
    let txt = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    txt.append(
        &Label::builder()
            .label(desc.title)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-title"])
            .build(),
    );
    txt.append(
        &Label::builder()
            .label(desc.subtitle)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-desc"])
            .build(),
    );
    bottom.append(&txt);
    bottom.append(&add_toggle_pill(ctx, model, desc.id, added, set_error));
    card.append(&bottom);
    card
}

fn plugin_gallery_card(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    plugin: &InstalledPluginInfo,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let wid = format!("plugin:{}", plugin.id);
    let added = model.is_enabled(&wid);
    let card = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .hexpand(true)
        .css_classes(["flash-widget-gallery-card"])
        .build();
    let txt = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    txt.append(
        &Label::builder()
            .label(plugin.display_name())
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-title"])
            .build(),
    );
    txt.append(
        &Label::builder()
            .label(if plugin.description.is_empty() {
                plugin.id.as_str()
            } else {
                plugin.description.as_str()
            })
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-desc"])
            .build(),
    );
    card.append(&txt);
    card.append(&add_toggle_pill(ctx, model, &wid, added, set_error));
    card
}

fn add_toggle_pill(
    ctx: &Rc<SettingsContext>,
    model: &WidgetsModel,
    widget_id: &str,
    added: bool,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> Button {
    let btn = Button::builder()
        .label(if added { "\u{2713} Added" } else { "+ Add" })
        .valign(Align::Center)
        .css_classes(if added {
            vec!["flash-widget-inline-pill", "added"]
        } else {
            vec!["flash-widget-inline-pill"]
        })
        .build();
    let ctx_c = ctx.clone();
    let err_c = set_error.clone();
    let order = model.order.clone();
    let slots = model.plugin_slots.clone();
    let wid = widget_id.to_owned();
    btn.connect_clicked(move |_| {
        let mut next_order = order.clone();
        let mut next_slots = slots.clone();
        if let Some(pid) = wid.strip_prefix("plugin:") {
            if added {
                next_slots.retain(|p| p != pid);
            } else if !next_slots.iter().any(|p| p == pid) {
                next_slots.push(pid.to_owned());
            }
        } else if added {
            next_order.retain(|o| o != &wid);
        } else if !next_order.iter().any(|o| o == &wid) {
            next_order.push(wid.clone());
        }
        send_widgets_cmd(
            &ctx_c,
            json!({
                "op": "widgets_set_order",
                "order": next_order,
                "plugin_slots": next_slots
            }),
            &err_c,
        );
    });
    btn
}

fn mini_preview(desc: &WidgetDescriptor) -> GtkBox {
    let box_ = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6)
        .hexpand(true)
        .css_classes(["flash-widget-gallery-preview"])
        .build();
    let (badge, b_kind) = match desc.id {
        "now_playing" => ("Playing", "live"),
        "next_event" => ("In 12m", "urgent"),
        "weather" => ("22\u{00B0}C", "live"),
        "system_monitor" => ("18%", "live"),
        "focus_timer" => ("25:00", "live"),
        "world_clock" => ("Global", "idle"),
        "pinned_notes" => ("2 tasks", "idle"),
        "clipboard_quick" => ("2m ago", "idle"),
        _ => ("Ready", "idle"),
    };
    let head = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .valign(Align::Center)
        .build();
    head.append(
        &Label::builder()
            .label(desc.title.to_ascii_uppercase())
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-widget-eyebrow"])
            .build(),
    );
    head.append(
        &Label::builder()
            .label(badge)
            .css_classes(vec!["flash-widget-badge", b_kind])
            .build(),
    );
    box_.append(&head);

    let (title, sub) = match desc.id {
        "now_playing" => ("Midnight City", "M83 \u{00B7} Playing"),
        "next_event" => ("Design Sync", "15:00 \u{2013} 15:30"),
        "weather" => (
            "22\u{00B0}",
            "H:25\u{00B0} L:16\u{00B0} \u{00B7} Partly Cloudy",
        ),
        "system_monitor" => ("CPU 18% \u{00B7} RAM 62%", "Live hardware gauges"),
        "focus_timer" => (
            "5m \u{00B7} 15m \u{00B7} 25m \u{00B7} 45m",
            "Quick-start Pomodoro",
        ),
        "world_clock" => ("IST 17:32 \u{00B7} LON 14:32", "NYC 09:32"),
        "pinned_notes" => (
            "\u{2610} Ship Bento widgets",
            "\u{2611} Check design tokens",
        ),
        "clipboard_quick" => ("#D6CFC2", "Color swatch \u{00B7} 1-click Copy"),
        _ => ("Architecture Review", "Start or resume a chat"),
    };
    box_.append(
        &Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-widget-title"])
            .build(),
    );
    box_.append(
        &Label::builder()
            .label(sub)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-widget-micro"])
            .build(),
    );
    box_
}
