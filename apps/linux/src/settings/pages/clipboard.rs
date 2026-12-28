//! Clipboard page matching `ClipboardPage.swift` (Linux-supported controls only).

use std::rc::Rc;

use flash_core::plugins::clipboard::ClipClear;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::settings::pages::advanced::confirm_sheet;

const RETENTION_CHOICES: &[(i64, &str)] = &[
    (1, "1 Day"),
    (7, "7 Days"),
    (30, "30 Days"),
    (90, "90 Days"),
    (180, "6 Months"),
    (365, "1 Year"),
    (0, "Unlimited"),
];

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

    // History
    let (hist_sec, hist_card) = kit::section("History");
    let cleared_note = kit::note_muted("");
    cleared_note.set_visible(false);
    kit::card_row(
        &hist_card,
        "Clipboard history",
        None,
        true,
        &kit::note_muted("On"),
    );
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let note_c = cleared_note.clone();
        let clear_btn = kit::button("Clear\u{2026}", move || {
            confirm_sheet(
                &ctx_c,
                "Clear clipboard history?",
                "Unpinned clipboard entries will be deleted. Pinned entries stay.",
                "Delete All",
                {
                    let ctx_k = ctx_c.clone();
                    let err_k = err_c.clone();
                    let note_k = note_c.clone();
                    move || {
                        match ctx_k.core.clip_clear(ClipClear::Unpinned) {
                            Ok(n) => {
                                err_k(None);
                                note_k.set_label(&if n == 1 {
                                    "Deleted 1 clip".to_owned()
                                } else {
                                    format!("Deleted {n} clips")
                                });
                                note_k.set_visible(true);
                            }
                            Err(e) => err_k(Some(e.to_string())),
                        }
                        ctx_k.sheets.dismiss();
                    }
                },
            );
        });
        kit::card_row(
            &hist_card,
            "Clear clipboard history",
            Some("Pinned clips stay."),
            true,
            &clear_btn,
        );
    }

    {
        let days = ctx.store.get_int("clipboard_history.retention_days");
        let mut opts: Vec<(String, String)> = RETENTION_CHOICES
            .iter()
            .map(|&(d, l)| (d.to_string(), l.to_owned()))
            .collect();
        if !RETENTION_CHOICES.iter().any(|&(d, _)| d == days) {
            opts.push((days.to_string(), format!("{days} Days")));
        }
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &days.to_string(), move |val| {
            if let Ok(n) = val.parse::<i64>() {
                err_c(
                    ctx_c
                        .store
                        .set_int("clipboard_history.retention_days", n)
                        .err(),
                );
            }
        });
        kit::card_row(
            &hist_card,
            "Keep history for",
            Some("Older unpinned clips are deleted"),
            true,
            &dd,
        );
    }

    {
        let seq = ctx.store.get_int("clipboard.paste_sequence_timeout_s");
        let opts = vec![
            ("30".to_owned(), "30 seconds".to_owned()),
            ("60".to_owned(), "60 seconds".to_owned()),
            ("180".to_owned(), "3 minutes".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &seq.to_string(), move |val| {
            if let Ok(n) = val.parse::<i64>() {
                err_c(
                    ctx_c
                        .store
                        .set_int("clipboard.paste_sequence_timeout_s", n)
                        .err(),
                );
            }
        });
        kit::card_row(
            &hist_card,
            "Paste Sequentially reset",
            Some("Reset back to the newest clip after inactivity"),
            true,
            &dd,
        );
    }
    cleared_note.set_margin_start(css::CARD_PAD_H as i32);
    cleared_note.set_margin_bottom(css::CARD_COMPACT_PAD_V as i32);
    hist_card.append(&cleared_note);
    stack.append(&hist_sec);

    // Ignored apps
    let (ign_sec, ign_card) = kit::section("Never record copies from");
    let ignored = ctx.store.get_string_list("clipboard.ignored_apps");
    for app_id in &ignored {
        let ctx_c = ctx.clone();
        let id_c = app_id.clone();
        let err_c = set_error.clone();
        let rm = kit::button("Remove", move || {
            let mut next = ctx_c.store.get_string_list("clipboard.ignored_apps");
            next.retain(|v| v != &id_c);
            match ctx_c.store.set_string_list("clipboard.ignored_apps", &next) {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        kit::card_row(&ign_card, app_id, None, true, &rm);
    }
    {
        let add_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let ed = kit::entry("App ID (e.g. org.keepassxc.KeePassXC)", "", 0);
        ed.set_hexpand(true);
        let ctx_c = ctx.clone();
        let ed_c = ed.clone();
        let err_c = set_error.clone();
        let add_btn = kit::button("Add", move || {
            let val = ed_c.text().trim().to_owned();
            if val.is_empty() {
                return;
            }
            let mut next = ctx_c.store.get_string_list("clipboard.ignored_apps");
            if !next.contains(&val) {
                next.push(val);
            }
            match ctx_c.store.set_string_list("clipboard.ignored_apps", &next) {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        if ign_card.first_child().is_some() {
            kit::add_divider(&ign_card);
        }
        add_row.append(&ed);
        add_row.append(&add_btn);
        ign_card.append(&add_row);
    }
    let marker_note = kit::note_muted(
        "Copies marked as passwords or temporary by other apps are never recorded.",
    );
    marker_note.set_margin_start(css::CARD_PAD_H as i32);
    marker_note.set_margin_end(css::CARD_PAD_H as i32);
    marker_note.set_margin_bottom(css::CARD_COMPACT_PAD_V as i32);
    ign_card.append(&marker_note);
    stack.append(&ign_sec);

    // Privacy & Encryption (`clipboard_history.encrypt_at_rest`)
    let (enc_sec, enc_card) = kit::section("Privacy & Encryption");
    {
        let on = ctx.store.get_bool("clipboard_history.encrypt_at_rest");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(on, move |val| {
            err_c(
                ctx_c
                    .store
                    .set_bool("clipboard_history.encrypt_at_rest", val)
                    .err(),
            );
        });
        kit::card_row(
            &enc_card,
            "Encrypt clipboard history at rest",
            Some(
                "Clip text, metadata, and saved files are encrypted with a key in your system keyring. Turning this on or off rewrites the whole history.",
            ),
            true,
            &sw,
        );
    }
    stack.append(&enc_sec);

    // Per-App Auto-Tags
    let (tag_sec, tag_card) = kit::section("Per-App Auto-Tags");
    let rules = ctx.store.get_string_map("clipboard_history.app_tags");
    for (app_id, tags) in &rules {
        let ctx_c = ctx.clone();
        let id_c = app_id.clone();
        let err_c = set_error.clone();
        let rm = kit::button("Remove", move || {
            let mut next = ctx_c.store.get_string_map("clipboard_history.app_tags");
            next.remove(&id_c);
            match ctx_c
                .store
                .set_string_map("clipboard_history.app_tags", &next)
            {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        kit::card_row(&tag_card, app_id, Some(tags), true, &rm);
    }
    {
        if tag_card.first_child().is_some() {
            kit::add_divider(&tag_card);
        }
        let add_wrap = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::ROW_SPACING as i32)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        add_wrap.append(
            &Label::builder()
                .label("Add Rule")
                .xalign(0.0)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .build();
        let app_ed = kit::entry("App ID", "", 0);
        app_ed.set_hexpand(true);
        let tags_ed = kit::entry("code, dev", "", 0);
        tags_ed.set_hexpand(true);
        let ctx_c = ctx.clone();
        let app_c = app_ed.clone();
        let tags_c = tags_ed.clone();
        let err_c = set_error.clone();
        let add_btn = kit::button("Add", move || {
            let id = app_c.text().trim().to_owned();
            let tags = tags_c.text().trim().to_owned();
            if id.is_empty() || tags.is_empty() {
                return;
            }
            let mut next = ctx_c.store.get_string_map("clipboard_history.app_tags");
            next.insert(id, tags);
            match ctx_c
                .store
                .set_string_map("clipboard_history.app_tags", &next)
            {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        row.append(&app_ed);
        row.append(&tags_ed);
        row.append(&add_btn);
        add_wrap.append(&row);
        tag_card.append(&add_wrap);
    }
    stack.append(&tag_sec);

    // Selected Text (`text.copy_fallback`)
    let (sel_sec, sel_card) = kit::section("Selected Text");
    {
        let on = ctx.store.get_bool("text.copy_fallback");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(on, move |val| {
            err_c(ctx_c.store.set_bool("text.copy_fallback", val).err());
        });
        kit::card_row(
            &sel_card,
            "Copy the selection when an app does not share it",
            Some("The copy may appear in other clipboard histories."),
            true,
            &sw,
        );
    }
    stack.append(&sel_sec);

    // Text in Images (`text_in_images.enabled`)
    let (ocr_sec, ocr_card) = kit::section("Text in Images");
    {
        let on = ctx.store.get_bool("text_in_images.enabled");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(on, move |val| {
            err_c(ctx_c.store.set_bool("text_in_images.enabled", val).err());
        });
        kit::card_row(
            &ocr_card,
            "Read text in copied images and screenshots",
            Some("More in the Store"),
            true,
            &sw,
        );
    }
    stack.append(&ocr_sec);

    stack.append(&error_slot);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}
