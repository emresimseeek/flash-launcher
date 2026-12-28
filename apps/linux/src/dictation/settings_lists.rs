//! Dictation Settings sections for hotkey/sound behaviour, per-app styles, vocabulary, and history.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation};

use crate::panel::with_app_state;
use crate::settings::{SettingsContext, css, kit};

use super::settings::{ErrorSink, NoticeSink};
use super::{DictationDuckMode, DictationStyle, DictationTriggerMode};

#[derive(Debug, Clone)]
struct HistoryItem {
    id: String,
    text: String,
    style: String,
    created_at_ms: i64,
}

fn parse_history_items(raw: &str) -> Vec<HistoryItem> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            Some(HistoryItem {
                id: v.get("id")?.as_str()?.to_owned(),
                text: v.get("text")?.as_str()?.to_owned(),
                style: v.get("style")?.as_str()?.to_owned(),
                created_at_ms: v.get("createdAtMs")?.as_i64()?,
            })
        })
        .collect()
}

pub(super) fn build_behaviour_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    set_error: &ErrorSink,
) {
    let (sec, card) = kit::section("Hotkey & Sound");

    let cur_mode =
        DictationTriggerMode::from_setting(&ctx.store.get_string("dictation.hotkey_mode"));
    let mode_opts = vec![
        ("toggle".to_owned(), "Toggle".to_owned()),
        ("hold".to_owned(), "Hold".to_owned()),
        ("double_tap".to_owned(), "Double-Tap".to_owned()),
    ];
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&mode_opts, cur_mode.as_str(), move |val| {
            err_c(ctx_c.store.set_string("dictation.hotkey_mode", &val).err());
        });
        kit::card_row(
            &card,
            "Hotkey Mode",
            Some("Set the key under Shortcuts > Dictate. Hold mode binds key release on Hyprland."),
            true,
            &dd,
        );
    }

    let cur_duck = DictationDuckMode::from_setting(&ctx.store.get_string("dictation.duck_audio"));
    let duck_opts = vec![
        ("off".to_owned(), "Off".to_owned()),
        ("duck".to_owned(), "Duck".to_owned()),
        ("mute".to_owned(), "Mute".to_owned()),
    ];
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&duck_opts, cur_duck.as_str(), move |val| {
            err_c(ctx_c.store.set_string("dictation.duck_audio", &val).err());
        });
        kit::card_row(
            &card,
            "While Listening",
            Some("Lower or mute output volume while recording; restored automatically when done"),
            true,
            &dd,
        );
    }

    let keep_history = ctx.store.get_bool("dictation.keep_history");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(keep_history, move |on| {
            err_c(ctx_c.store.set_bool("dictation.keep_history", on).err());
        });
        kit::card_row(
            &card,
            "Keep History",
            Some("Saved locally on this machine only"),
            true,
            &sw,
        );
    }
    stack.append(&sec);
}

pub(super) fn build_styles_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    set_error: &ErrorSink,
) {
    let (sec, card) = kit::section("Styles");
    let auto_styling = ctx.store.get_bool("dictation.auto_styling");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(auto_styling, move |on| {
            err_c(ctx_c.store.set_bool("dictation.auto_styling", on).err());
        });
        kit::card_row(
            &card,
            "Auto-Styling",
            Some("Formal in mail, casual in chat, code in editors"),
            true,
            &sw,
        );
    }

    let selected_style = Rc::new(RefCell::new("formal".to_owned()));
    let add_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    let app_entry = kit::entry("Window class (e.g. kitty)", "", 220);
    let style_opts = vec![
        ("formal".to_owned(), "Formal".to_owned()),
        ("casual".to_owned(), "Casual".to_owned()),
        ("code".to_owned(), "Code".to_owned()),
        ("raw".to_owned(), "Raw".to_owned()),
    ];
    let style_dd = kit::dropdown(&style_opts, "formal", {
        let sel = Rc::clone(&selected_style);
        move |val| *sel.borrow_mut() = val
    });
    let add_btn = kit::button("Add", {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let entry = app_entry.clone();
        let sel = Rc::clone(&selected_style);
        move || {
            let app_id = entry.text().trim().to_owned();
            if app_id.is_empty() {
                return;
            }
            let mut map = ctx_c.store.get_string_map("dictation.app_styles");
            map.insert(app_id, sel.borrow().clone());
            err_c(
                ctx_c
                    .store
                    .set_string_map("dictation.app_styles", &map)
                    .err(),
            );
            ctx_c.rebuild_current_page();
        }
    });
    add_row.append(&app_entry);
    add_row.append(&style_dd);
    add_row.append(&add_btn);
    kit::add_divider(&card);
    card.append(&add_row);

    for (app_id, style) in ctx.store.get_string_map("dictation.app_styles") {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let id_rm = app_id.clone();
        let rm = kit::button("Remove", move || {
            let mut map = ctx_c.store.get_string_map("dictation.app_styles");
            map.remove(&id_rm);
            err_c(
                ctx_c
                    .store
                    .set_string_map("dictation.app_styles", &map)
                    .err(),
            );
            ctx_c.rebuild_current_page();
        });
        kit::card_row(
            &card,
            &app_id,
            Some(DictationStyle::parse(&style).title()),
            true,
            &rm,
        );
    }
    stack.append(&sec);
}

pub(super) fn build_vocabulary_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    set_error: &ErrorSink,
) {
    let (sec, card) = kit::section("Vocabulary");
    let custom = ctx.store.get_string_list("dictation.vocabulary");
    let defaults: Vec<String> = ctx
        .core
        .dictation_command_json(r#"{"op":"default_vocabulary"}"#)
        .ok()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();

    let add_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    let term_entry = kit::entry("Add a word or name", "", 280);
    let add_btn = kit::button("Add", {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let entry = term_entry.clone();
        move || {
            let term = entry.text().trim().to_owned();
            if term.is_empty() {
                return;
            }
            let mut next = ctx_c.store.get_string_list("dictation.vocabulary");
            if !next.iter().any(|t| t.eq_ignore_ascii_case(&term)) {
                next.push(term);
                err_c(
                    ctx_c
                        .store
                        .set_string_list("dictation.vocabulary", &next)
                        .err(),
                );
            }
            ctx_c.rebuild_current_page();
        }
    });
    add_row.append(&term_entry);
    add_row.append(&add_btn);
    card.append(&add_row);

    for term in custom {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let t_rm = term.clone();
        let rm = kit::button("Remove", move || {
            let mut next = ctx_c.store.get_string_list("dictation.vocabulary");
            next.retain(|t| t != &t_rm);
            err_c(
                ctx_c
                    .store
                    .set_string_list("dictation.vocabulary", &next)
                    .err(),
            );
            ctx_c.rebuild_current_page();
        });
        kit::card_row(&card, &term, None, true, &rm);
    }

    if !defaults.is_empty() {
        let note_row = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(4)
            .css_classes(["flash-settings-row"])
            .build();
        note_row.append(&kit::note_muted(&format!(
            "{} built-in terms are always known.",
            defaults.len()
        )));
        note_row.append(&kit::note_muted(&defaults.join(" \u{00B7} ")));
        kit::add_divider(&card);
        card.append(&note_row);
    }
    stack.append(&sec);
}

pub(super) fn build_history_section(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    set_error: &ErrorSink,
    set_notice: &NoticeSink,
) {
    let (sec, card) = kit::section("History");
    let items: Vec<HistoryItem> = ctx
        .core
        .dictation_command_json(r#"{"op":"history_list","limit":200}"#)
        .ok()
        .map(|j| parse_history_items(&j))
        .unwrap_or_default();

    if items.is_empty() {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .css_classes(["flash-settings-row"])
            .build();
        row.append(&kit::note_muted("No dictations yet"));
        card.append(&row);
        stack.append(&sec);
        return;
    }

    for item in items {
        let wrap = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let top = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        let text_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        text_col.append(
            &Label::builder()
                .label(&item.text)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        text_col.append(
            &Label::builder()
                .label(format!(
                    "{} \u{00B7} {}",
                    DictationStyle::parse(&item.style).title(),
                    format_history_ts(item.created_at_ms)
                ))
                .xalign(0.0)
                .css_classes(["flash-settings-row-desc"])
                .build(),
        );

        let editor = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .visible(false)
            .build();
        let heard_e = kit::entry("Misheard word", "", 160);
        let arrow = Label::builder()
            .label("\u{2192}")
            .css_classes(["flash-settings-row-desc"])
            .build();
        let repl_e = kit::entry("Correct term", "", 160);
        let learn_btn = kit::button("Learn", {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let notice_c = set_notice.clone();
            let h = heard_e.clone();
            let r = repl_e.clone();
            move || {
                let hk = h.text().trim().to_owned();
                let rv = r.text().trim().to_owned();
                if hk.is_empty() || rv.is_empty() {
                    return;
                }
                let mut next = ctx_c.store.get_string_map("dictation_smart.replacements");
                next.insert(hk.clone(), rv.clone());
                match ctx_c
                    .store
                    .set_string_map("dictation_smart.replacements", &next)
                {
                    Ok(()) => {
                        notice_c(Some(format!("Learned replacement: {hk} \u{2192} {rv}")));
                        ctx_c.rebuild_current_page();
                    }
                    Err(e) => err_c(Some(e)),
                }
            }
        });
        let cancel_ed_btn = kit::button("Cancel", {
            let ed = editor.clone();
            move || ed.set_visible(false)
        });
        editor.append(&heard_e);
        editor.append(&arrow);
        editor.append(&repl_e);
        editor.append(&learn_btn);
        editor.append(&cancel_ed_btn);

        let actions = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        let fix_btn = kit::button("Fix & Learn", {
            let ed = editor.clone();
            move || ed.set_visible(!ed.is_visible())
        });
        let copy_btn = kit::button("Copy", {
            let text = item.text.clone();
            let notice_c = set_notice.clone();
            move || {
                crate::tools::helpers::copy_to_clipboard(&text);
                notice_c(Some("Copied.".to_owned()));
            }
        });
        let paste_btn = kit::button("Paste", {
            let text = item.text.clone();
            let notice_c = set_notice.clone();
            move || {
                let t = text.clone();
                with_app_state(move |st| {
                    st.copy_text_own(&t);
                    st.paste_into_previous_window();
                });
                notice_c(Some("Pasted.".to_owned()));
            }
        });
        let del_btn = kit::button("Delete", {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let id = item.id.clone();
            move || {
                let cmd = serde_json::json!({ "op": "history_delete", "id": id }).to_string();
                err_c(
                    ctx_c
                        .core
                        .dictation_command_json(&cmd)
                        .err()
                        .map(|e| e.to_string()),
                );
                ctx_c.rebuild_current_page();
            }
        });
        actions.append(&fix_btn);
        actions.append(&copy_btn);
        actions.append(&paste_btn);
        actions.append(&del_btn);

        top.append(&text_col);
        top.append(&actions);
        wrap.append(&top);
        wrap.append(&editor);

        if card.first_child().is_some() {
            kit::add_divider(&card);
        }
        card.append(&wrap);
    }

    let clear_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .halign(Align::End)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    let clear_btn = kit::button("Clear All", {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        move || {
            err_c(
                ctx_c
                    .core
                    .dictation_command_json(r#"{"op":"history_clear"}"#)
                    .err()
                    .map(|e| e.to_string()),
            );
            ctx_c.rebuild_current_page();
        }
    });
    clear_row.append(&clear_btn);
    kit::add_divider(&card);
    card.append(&clear_row);
    stack.append(&sec);
}

fn format_history_ts(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    let day_secs = secs % 86_400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    format!("{h:02}:{m:02} UTC")
}
