//! Fallbacks page matching `FallbacksPage.swift`.

use std::rc::Rc;

use flash_core::plugins::fallbacks::FallbackEdit;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Image, Label, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::icons;
use crate::settings::kit;
use crate::settings::lists;
use crate::theme;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let set_error = {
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

    let entries = ctx
        .core
        .fallback_list()
        .map(|b| lists::decode_fallbacks(&b))
        .unwrap_or_default();
    let shown: Vec<_> = entries.iter().filter(|e| !e.hidden).collect();
    let hidden: Vec<_> = entries.iter().filter(|e| e.hidden).collect();
    let palette = theme::current_palette();

    // Shown
    let (shown_sec, shown_card) = kit::section("Shown");
    let intro = GtkBox::builder()
        .css_classes(["flash-settings-row", "compact"])
        .build();
    intro.append(&kit::note_muted(
        "Shown at the end of every search, with what you typed.",
    ));
    shown_card.append(&intro);
    for (idx, entry) in shown.iter().enumerate() {
        kit::add_divider(&shown_card);
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let text = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .hexpand(true)
            .valign(Align::Center)
            .build();
        text.append(
            &Label::builder()
                .label(&entry.title)
                .xalign(0.0)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        text.append(&kit::note_muted(lists::kind_label(entry.kind)));
        row.append(&text);

        let up = glyph_btn("chevron-up", "Move Up", palette.text_secondary);
        up.set_sensitive(idx > 0);
        {
            let ctx_c = ctx.clone();
            let key_c = entry.item_key.clone();
            let err_c = set_error.clone();
            up.connect_clicked(move |_| {
                match ctx_c
                    .core
                    .fallback_edit(&key_c, FallbackEdit::Move((idx - 1) as u32))
                {
                    Ok(()) => {
                        err_c(None);
                        ctx_c.rebuild_current_page();
                    }
                    Err(e) => err_c(Some(e.to_string())),
                }
            });
        }
        let down = glyph_btn("chevron-down", "Move Down", palette.text_secondary);
        down.set_sensitive(idx + 1 < shown.len());
        {
            let ctx_c = ctx.clone();
            let key_c = entry.item_key.clone();
            let err_c = set_error.clone();
            down.connect_clicked(move |_| {
                match ctx_c
                    .core
                    .fallback_edit(&key_c, FallbackEdit::Move((idx + 1) as u32))
                {
                    Ok(()) => {
                        err_c(None);
                        ctx_c.rebuild_current_page();
                    }
                    Err(e) => err_c(Some(e.to_string())),
                }
            });
        }
        let ctx_r = ctx.clone();
        let key_r = entry.item_key.clone();
        let err_r = set_error.clone();
        let rm = kit::button("Remove", move || {
            match ctx_r.core.fallback_edit(&key_r, FallbackEdit::Remove) {
                Ok(()) => {
                    err_r(None);
                    ctx_r.rebuild_current_page();
                }
                Err(e) => err_r(Some(e.to_string())),
            }
        });
        row.append(&up);
        row.append(&down);
        row.append(&rm);
        shown_card.append(&row);
    }
    stack.append(&shown_sec);

    // Removed
    if !hidden.is_empty() {
        let (hid_sec, hid_card) = kit::section("Removed");
        for entry in hidden {
            let ctx_c = ctx.clone();
            let key_c = entry.item_key.clone();
            let err_c = set_error.clone();
            let btn = kit::button("Add", move || {
                match ctx_c.core.fallback_edit(&key_c, FallbackEdit::Add) {
                    Ok(()) => {
                        err_c(None);
                        ctx_c.rebuild_current_page();
                    }
                    Err(e) => err_c(Some(e.to_string())),
                }
            });
            kit::card_row(&hid_card, &entry.title, None, true, &btn);
        }
        stack.append(&hid_sec);
    }
    stack.append(&error_slot);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn glyph_btn(glyph: &str, tooltip: &str, color_rgb: u32) -> Button {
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
