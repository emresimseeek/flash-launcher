//! Embedded "Migrate from Another Launcher (30-Second Switch)" section for Settings > Import & Export,
//! matching `MigratorSectionView` and `MigratorPreviewSheet` in `MigratorSheetView.swift`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, FileDialog, Label, Orientation, PasswordEntry, PolicyType, ScrolledWindow,
};
use serde_json::{Value as JsonValue, json};

use crate::settings::{SettingsContext, css, kit};

#[derive(Clone)]
struct MigratorDraft {
    path: Option<PathBuf>,
    format: String,
    conflict_policy: String,
    passphrase: String,
    snippets: bool,
    quicklinks: bool,
    aliases: bool,
    hotkeys: bool,
    window_layouts: bool,
    preview: Option<JsonValue>,
    formats: Vec<(String, String)>,
}

impl Default for MigratorDraft {
    fn default() -> Self {
        Self {
            path: None,
            format: "auto".to_owned(),
            conflict_policy: "skip".to_owned(),
            passphrase: String::new(),
            snippets: true,
            quicklinks: true,
            aliases: true,
            hotkeys: true,
            window_layouts: true,
            preview: None,
            formats: vec![("auto".to_owned(), "Auto-Detect".to_owned())],
        }
    }
}

pub(super) type StatusFn = Rc<dyn Fn(&str, bool)>;

pub(super) fn build_section(ctx: &Rc<SettingsContext>, set_status: &StatusFn) -> GtkBox {
    let draft = Rc::new(RefCell::new(MigratorDraft::default()));
    if let Ok(raw) = ctx.core.migrator_command_json(r#"{"op":"formats"}"#)
        && let Ok(val) = serde_json::from_str::<JsonValue>(&raw)
        && let Some(arr) = val.get("formats").and_then(JsonValue::as_array)
    {
        let mut opts = vec![("auto".to_owned(), "Auto-Detect".to_owned())];
        for f in arr {
            if let (Some(id), Some(label)) = (
                f.get("id").and_then(JsonValue::as_str),
                f.get("label").and_then(JsonValue::as_str),
            ) {
                opts.push((id.to_owned(), label.to_owned()));
            }
        }
        draft.borrow_mut().formats = opts;
    }

    let (sec, card) = kit::section("Migrate from Another Launcher (30-Second Switch)");
    let summary_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let file_sub = Label::builder()
        .label("Import snippets, quicklinks, aliases, hotkeys, and window layouts from a JSON, ZIP, gzip, CSV, or local backup file")
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-settings-row-desc"])
        .build();

    let preview_btn = kit::button("Preview", {
        let ctx_p = ctx.clone();
        let dr_p = draft.clone();
        let st_p = set_status.clone();
        let sum_p = summary_slot.clone();
        move || {
            run_preview(&ctx_p, &dr_p, &st_p, &sum_p, true);
        }
    });
    preview_btn.set_visible(false);

    let unlock_btn = kit::button("Unlock", {
        let ctx_u = ctx.clone();
        let dr_u = draft.clone();
        let st_u = set_status.clone();
        let sum_u = summary_slot.clone();
        move || {
            run_preview(&ctx_u, &dr_u, &st_u, &sum_u, true);
        }
    });
    unlock_btn.set_visible(false);

    // Source file row
    {
        let right = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        let choose_btn = kit::primary_button("Choose File\u{2026}", {
            let ctx_f = ctx.clone();
            let dr_f = draft.clone();
            let fsub = file_sub.clone();
            let pbtn = preview_btn.clone();
            let ubtn = unlock_btn.clone();
            let st_f = set_status.clone();
            let sum_f = summary_slot.clone();
            move || {
                let dialog = FileDialog::builder()
                    .title("Choose Launcher Archive or Export")
                    .build();
                let ctx_d = ctx_f.clone();
                let dr_d = dr_f.clone();
                let fsub_d = fsub.clone();
                let pbtn_d = pbtn.clone();
                let ubtn_d = ubtn.clone();
                let st_d = st_f.clone();
                let sum_d = sum_f.clone();
                dialog.open(Some(&ctx_f.window), gio::Cancellable::NONE, move |res| {
                    let Ok(file) = res else { return };
                    let Some(path) = file.path() else { return };
                    let name = path.file_name().map_or_else(
                        || "archive".to_owned(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    dr_d.borrow_mut().path = Some(path);
                    fsub_d.set_label(&format!("Selected: {name}"));
                    pbtn_d.set_visible(true);
                    ubtn_d.set_visible(true);
                    run_preview(&ctx_d, &dr_d, &st_d, &sum_d, true);
                });
            }
        });
        right.append(&choose_btn);
        right.append(&preview_btn);

        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SHEET_SPACING as i32)
            .valign(Align::Center)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let left = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::TINY_GAP as i32)
            .hexpand(true)
            .build();
        left.append(
            &Label::builder()
                .label("Launcher Archive or Export")
                .xalign(0.0)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        left.append(&file_sub);
        row.append(&left);
        row.append(&right);
        card.append(&row);
    }

    // Input format dropdown
    {
        let opts = draft.borrow().formats.clone();
        let dr = draft.clone();
        let dd = kit::dropdown(&opts, "auto", move |val| {
            dr.borrow_mut().format = val;
        });
        kit::card_row(
            &card,
            "Input Format",
            Some("Auto-detect inspects magic bytes and schema structure locally"),
            true,
            &dd,
        );
    }

    // Conflict policy
    {
        let dr = draft.clone();
        let seg = kit::segmented_control(
            &[
                ("skip", "Skip"),
                ("overwrite", "Overwrite"),
                ("keep_both", "Keep Both"),
            ],
            "skip",
            move |val| dr.borrow_mut().conflict_policy = val,
        );
        kit::card_row(
            &card,
            "When Items Already Exist",
            Some("Choose how collisions with existing items are handled"),
            true,
            &seg,
        );
    }

    // Optional archive passphrase
    {
        let pw = PasswordEntry::builder()
            .placeholder_text("Passphrase")
            .show_peek_icon(true)
            .width_request(css::ROW_FIELD_WIDTH as i32)
            .css_classes(["flash-settings-entry"])
            .build();
        let dr = draft.clone();
        pw.connect_changed(move |e| dr.borrow_mut().passphrase = e.text().to_string());
        let right = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        right.append(&pw);
        right.append(&unlock_btn);
        kit::card_row(
            &card,
            "Archive Passphrase (Optional)",
            Some("Only needed for encrypted exports; kept in memory only and never logged"),
            true,
            &right,
        );
    }

    // Category toggles
    for (title, sub, key) in [
        (
            "Snippets",
            "Text expansions, keywords, and tags",
            "snippets",
        ),
        (
            "Quicklinks",
            "Web search templates and folder links",
            "quicklinks",
        ),
        (
            "Aliases",
            "Short command and app trigger aliases",
            "aliases",
        ),
        (
            "Hotkeys",
            "Global keyboard shortcuts for commands and items",
            "hotkeys",
        ),
        (
            "Window Layouts",
            "Saved multi-window arrangements and presets",
            "window_layouts",
        ),
    ] {
        let dr = draft.clone();
        let sw = kit::switch(true, move |on| {
            let mut d = dr.borrow_mut();
            match key {
                "snippets" => d.snippets = on,
                "quicklinks" => d.quicklinks = on,
                "aliases" => d.aliases = on,
                "hotkeys" => d.hotkeys = on,
                "window_layouts" => d.window_layouts = on,
                _ => {}
            }
        });
        kit::card_row(&card, title, Some(sub), true, &sw);
    }

    card.append(&summary_slot);
    sec
}

fn build_request(op: &str, d: &MigratorDraft) -> Option<String> {
    let path = d.path.as_ref()?;
    let mut obj = json!({
        "op": op,
        "format": d.format,
        "path": path.to_string_lossy(),
        "conflict_policy": d.conflict_policy,
        "include": {
            "snippets": d.snippets,
            "quicklinks": d.quicklinks,
            "aliases": d.aliases,
            "hotkeys": d.hotkeys,
            "window_layouts": d.window_layouts,
        },
    });
    if !d.passphrase.is_empty()
        && let Some(m) = obj.as_object_mut()
    {
        m.insert("passphrase".to_owned(), json!(d.passphrase));
    }
    Some(obj.to_string())
}

fn run_preview(
    ctx: &Rc<SettingsContext>,
    draft: &Rc<RefCell<MigratorDraft>>,
    set_status: &StatusFn,
    summary_slot: &GtkBox,
    open_sheet: bool,
) {
    let req = {
        let d = draft.borrow();
        let Some(r) = build_request("preview", &d) else {
            return;
        };
        r
    };
    set_status("Scanning archive\u{2026}", false);
    let core = Arc::clone(&ctx.core);
    let (tx, rx) = std::sync::mpsc::channel();
    crate::panel::spawn_worker("flash-migrator-preview", move || {
        let res = core
            .migrator_command_json(&req)
            .map_err(|e| format!("Preview failed: {e}"))
            .and_then(|raw| {
                serde_json::from_str::<JsonValue>(&raw)
                    .map_err(|e| format!("Invalid preview response: {e}"))
            });
        let _ = tx.send(res);
    });
    let ctx_c = ctx.clone();
    let dr_c = draft.clone();
    let st_c = set_status.clone();
    let sum_c = summary_slot.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
        match rx.try_recv() {
            Ok(Ok(val)) => {
                dr_c.borrow_mut().preview = Some(val.clone());
                st_c("", false);
                render_summary_row(&ctx_c, &dr_c, &val, &st_c, &sum_c);
                if open_sheet {
                    show_preview_sheet(&ctx_c, &dr_c, &val, &st_c, &sum_c);
                }
                glib::ControlFlow::Break
            }
            Ok(Err(msg)) => {
                st_c(&msg, true);
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                st_c("Preview worker ended unexpectedly.", true);
                glib::ControlFlow::Break
            }
        }
    });
}

fn render_summary_row(
    ctx: &Rc<SettingsContext>,
    draft: &Rc<RefCell<MigratorDraft>>,
    preview: &JsonValue,
    set_status: &StatusFn,
    slot: &GtkBox,
) {
    while let Some(c) = slot.first_child() {
        slot.remove(&c);
    }
    let needs_pw = preview
        .get("needs_passphrase")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let label = preview
        .get("format_label")
        .or_else(|| preview.get("detected_format"))
        .and_then(JsonValue::as_str)
        .unwrap_or("Archive");
    let sub = if needs_pw {
        format!("Encrypted archive detected ({label}) \u{2014} enter passphrase to preview items")
    } else {
        let counts = preview.get("counts").unwrap_or(preview);
        let c = |k| counts.get(k).and_then(JsonValue::as_u64).unwrap_or(0);
        let conflicts = preview
            .get("conflicts")
            .and_then(JsonValue::as_array)
            .map_or(0, Vec::len);
        format!(
            "{label} \u{00B7} {} snippets \u{00B7} {} quicklinks \u{00B7} {} aliases \u{00B7} {} hotkeys \u{00B7} {} layouts \u{00B7} {conflicts} conflicts",
            c("snippets"),
            c("quicklinks"),
            c("aliases"),
            c("hotkeys"),
            c("window_layouts"),
        )
    };
    let btns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    {
        let ctx_o = ctx.clone();
        let dr_o = draft.clone();
        let pv_o = preview.clone();
        let st_o = set_status.clone();
        let sl_o = slot.clone();
        btns.append(&kit::button("Review & Apply\u{2026}", move || {
            show_preview_sheet(&ctx_o, &dr_o, &pv_o, &st_o, &sl_o);
        }));
    }
    {
        let dr_x = draft.clone();
        let sl_x = slot.clone();
        btns.append(&kit::button("Clear", move || {
            let mut d = dr_x.borrow_mut();
            d.path = None;
            d.preview = None;
            d.passphrase.clear();
            while let Some(c) = sl_x.first_child() {
                sl_x.remove(&c);
            }
        }));
    }
    kit::card_row(slot, "Ready to Review", Some(&sub), true, &btns);
}

fn show_preview_sheet(
    ctx: &Rc<SettingsContext>,
    draft: &Rc<RefCell<MigratorDraft>>,
    preview: &JsonValue,
    set_status: &StatusFn,
    summary_slot: &GtkBox,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    let needs_pw = preview
        .get("needs_passphrase")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let label = preview
        .get("format_label")
        .or_else(|| preview.get("detected_format"))
        .and_then(JsonValue::as_str)
        .unwrap_or("Archive");
    body.append(&kit::keycap_badge(label));

    if needs_pw {
        body.append(&kit::note_muted(
            "This archive is encrypted. Enter its passphrase to decrypt and preview items locally.",
        ));
        let pw = PasswordEntry::builder()
            .placeholder_text("Archive passphrase")
            .show_peek_icon(true)
            .css_classes(["flash-settings-entry"])
            .build();
        let dr_p = draft.clone();
        pw.connect_changed(move |e| dr_p.borrow_mut().passphrase = e.text().to_string());
        body.append(&pw);
        let footer = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .halign(Align::End)
            .build();
        let ctx_c = ctx.clone();
        footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));
        let ctx_u = ctx.clone();
        let dr_u = draft.clone();
        let st_u = set_status.clone();
        let sum_u = summary_slot.clone();
        footer.append(&kit::primary_button("Unlock Preview", move || {
            ctx_u.sheets.dismiss();
            run_preview(&ctx_u, &dr_u, &st_u, &sum_u, true);
        }));
        body.append(&footer);
        ctx.sheets.show("Migration Preview", &body);
        return;
    }

    let counts = preview.get("counts").unwrap_or(preview);
    let c = |k| counts.get(k).and_then(JsonValue::as_u64).unwrap_or(0);
    body.append(&kit::note_muted(&format!(
        "Snippets: {} \u{00B7} Quicklinks: {} \u{00B7} Aliases: {} \u{00B7} Hotkeys: {} \u{00B7} Window Layouts: {}",
        c("snippets"),
        c("quicklinks"),
        c("aliases"),
        c("hotkeys"),
        c("window_layouts"),
    )));

    if let Some(warnings) = preview.get("warnings").and_then(JsonValue::as_array)
        && !warnings.is_empty()
    {
        for w in warnings.iter().take(5).filter_map(JsonValue::as_str) {
            body.append(&kit::note_error(&format!("\u{2022} {w}")));
        }
    }

    if let Some(samples) = preview.get("sample_items").and_then(JsonValue::as_array)
        && !samples.is_empty()
    {
        let list_card = kit::card();
        let inner = GtkBox::builder().orientation(Orientation::Vertical).build();
        for (i, item) in samples.iter().take(50).enumerate() {
            if i > 0 {
                kit::add_divider(&inner);
            }
            let title = item.get("title").and_then(JsonValue::as_str).unwrap_or("");
            let kind = item.get("kind").and_then(JsonValue::as_str).unwrap_or("");
            let status = item.get("status").and_then(JsonValue::as_str).unwrap_or("");
            kit::card_row(&inner, title, Some(kind), true, &kit::note_muted(status));
        }
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .min_content_height(css::LIST_MIN_HEIGHT)
            .child(&inner)
            .build();
        list_card.append(&scroll);
        body.append(&list_card);
    }

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));

    let ctx_a = ctx.clone();
    let dr_a = draft.clone();
    let st_a = set_status.clone();
    footer.append(&kit::primary_button("Apply Migration", move || {
        let Some(req) = build_request("apply", &dr_a.borrow()) else {
            return;
        };
        ctx_a.sheets.dismiss();
        st_a("Applying migration\u{2026}", false);
        let core = Arc::clone(&ctx_a.core);
        let (tx, rx) = std::sync::mpsc::channel();
        crate::panel::spawn_worker("flash-migrator-apply", move || {
            let res = core
                .migrator_command_json(&req)
                .map(|_| "Migration applied successfully.".to_owned())
                .map_err(|e| format!("Migration failed: {e}"));
            let _ = tx.send(res);
        });
        let st_done = st_a.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
            match rx.try_recv() {
                Ok(Ok(msg)) => {
                    st_done(&msg, false);
                    glib::ControlFlow::Break
                }
                Ok(Err(msg)) => {
                    st_done(&msg, true);
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    st_done("Migration worker ended unexpectedly.", true);
                    glib::ControlFlow::Break
                }
            }
        });
    }));
    body.append(&footer);
    ctx.sheets.show("Migration Preview", &body);
}
