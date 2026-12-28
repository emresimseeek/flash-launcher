//! Import & Export page matching `StitchImportExportTab` in `ImportExportPage.swift`.

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use flash_core::export::ExportKind;
use flash_core::import::{ImportFile, ImportSource, ImportStatus};
use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, FileDialog, Label, Orientation, PolicyType, ScrolledWindow, Widget,
};

use crate::settings::SettingsContext;

type StatusFn = Rc<dyn Fn(&str, bool)>;
use crate::settings::css;
use crate::settings::kit;
use crate::settings::pages::advanced::confirm_sheet;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let status_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let set_status: super::import_migrator::StatusFn = {
        let slot = status_slot.clone();
        Rc::new(move |msg: &str, is_error: bool| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if !msg.is_empty() {
                let w = if is_error {
                    kit::note_error(msg)
                } else {
                    kit::note_muted(msg)
                };
                w.set_margin_start(css::CARD_PAD_H as i32);
                slot.append(&w);
            }
        })
    };

    // Migrate from Another Launcher (30-Second Switch)
    stack.append(&super::import_migrator::build_section(ctx, &set_status));

    // Import
    let (imp_sec, imp_card) = kit::section("Import");
    {
        let ctx_c = ctx.clone();
        let st = set_status.clone();
        let btn = kit::button("Choose File\u{2026}", move || {
            pick_import_file(&ctx_c, ImportSource::File, st.clone());
        });
        kit::card_row(
            &imp_card,
            "Snippets & Quicklinks File",
            Some("A Flash backup, a snippet JSON export, or an Espanso YAML file"),
            true,
            &btn,
        );
    }
    {
        let ctx_c = ctx.clone();
        let st = set_status.clone();
        let btn = kit::button("Choose Folder\u{2026}", move || {
            pick_import_folder(&ctx_c, ImportSource::Alfred, st.clone());
        });
        kit::card_row(
            &imp_card,
            "Alfred",
            Some("An exported Alfred snippets folder"),
            true,
            &btn,
        );
    }
    {
        let ctx_c = ctx.clone();
        let st = set_status.clone();
        let btn = kit::button("Choose Folder\u{2026}", move || {
            pick_import_folder(&ctx_c, ImportSource::Espanso, st.clone());
        });
        kit::card_row(
            &imp_card,
            "Espanso",
            Some("Your Espanso match folder"),
            true,
            &btn,
        );
    }
    {
        let ctx_c = ctx.clone();
        let st = set_status.clone();
        let btn = kit::button("Choose CSV\u{2026}", move || {
            pick_import_file(&ctx_c, ImportSource::TextExpanderCsv, st.clone());
        });
        kit::card_row(
            &imp_card,
            "TextExpander",
            Some("A TextExpander CSV export"),
            true,
            &btn,
        );
    }
    stack.append(&imp_sec);

    // Export
    let (exp_sec, exp_card) = kit::section("Export");
    for (title, desc, kind) in [
        (
            "Snippets",
            "Every snippet as JSON",
            ExportKind::SnippetsJson,
        ),
        (
            "Quicklinks",
            "Every quicklink as JSON",
            ExportKind::QuicklinksJson,
        ),
        (
            "Full Backup",
            "Settings, snippets and quicklinks in one file",
            ExportKind::Backup,
        ),
    ] {
        let ctx_c = ctx.clone();
        let st = set_status.clone();
        let btn = kit::button("Export\u{2026}", move || {
            run_export(&ctx_c, kind, st.clone());
        });
        kit::card_row(&exp_card, title, Some(desc), true, &btn);
    }
    stack.append(&exp_sec);

    // Restore
    let (res_sec, res_card) = kit::section("Restore");
    {
        let ctx_c = ctx.clone();
        let st = set_status.clone();
        let btn = kit::button("Restore\u{2026}", move || {
            pick_restore_backup(&ctx_c, st.clone());
        });
        kit::card_row(
            &res_card,
            "Restore Backup",
            Some("Flash saves a safety copy of your current data before applying it"),
            true,
            &btn,
        );
    }
    stack.append(&res_sec);
    stack.append(&status_slot);

    kit::page_scroll(css::ADVANCED_MAX_WIDTH, &stack).upcast()
}

fn pick_import_file(ctx: &Rc<SettingsContext>, source: ImportSource, status: StatusFn) {
    let dialog = FileDialog::builder().title("Choose Import File").build();
    let ctx_c = ctx.clone();
    dialog.open(Some(&ctx.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let Some(path) = file.path() else { return };
        match load_single_file(&path) {
            Ok((name, bytes)) => show_import_preview(&ctx_c, source, vec![(name, bytes)], status),
            Err(e) => status(&e, true),
        }
    });
}

fn pick_import_folder(ctx: &Rc<SettingsContext>, source: ImportSource, status: StatusFn) {
    let dialog = FileDialog::builder().title("Choose Folder").build();
    let ctx_c = ctx.clone();
    dialog.select_folder(Some(&ctx.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let Some(dir) = file.path() else { return };
        match load_folder_files(&dir) {
            Ok(files) if !files.is_empty() => show_import_preview(&ctx_c, source, files, status),
            Ok(_) => status("No matching files found in that folder.", true),
            Err(e) => status(&e, true),
        }
    });
}

fn load_single_file(path: &PathBuf) -> Result<(String, Vec<u8>), String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed to read file: {e}"))?;
    let name = path
        .file_name()
        .map_or_else(|| "import".to_owned(), |n| n.to_string_lossy().into_owned());
    Ok((name, bytes))
}

fn load_folder_files(dir: &PathBuf) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(cur) = stack.pop() {
        let entries = fs::read_dir(&cur).map_err(|e| format!("Failed to read folder: {e}"))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if stack.len() < 64 {
                    stack.push(p);
                }
            } else if p.is_file()
                && out.len() < 512
                && let Ok(bytes) = fs::read(&p)
            {
                let rel = p
                    .strip_prefix(dir)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, bytes));
            }
        }
    }
    Ok(out)
}

fn show_import_preview(
    ctx: &Rc<SettingsContext>,
    source: ImportSource,
    files: Vec<(String, Vec<u8>)>,
    status: StatusFn,
) {
    let borrowed: Vec<ImportFile<'_>> = files
        .iter()
        .map(|(name, bytes)| ImportFile { name, bytes })
        .collect();
    let preview = match ctx.core.import_preview(source, &borrowed) {
        Ok(p) => p,
        Err(e) => {
            status(&format!("Import preview failed: {e}"), true);
            return;
        }
    };

    let c = preview.counts;
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(&format!(
        "New: {} \u{00B7} Duplicates: {} \u{00B7} Without keyword: {} \u{00B7} Invalid: {} \u{00B7} Over cap: {}",
        c.added, c.duplicates, c.without_keyword, c.invalid, c.over_cap
    )));

    let list_card = kit::card();
    let list_inner = GtkBox::builder().orientation(Orientation::Vertical).build();
    for (idx, item) in preview.items.iter().take(50).enumerate() {
        if idx > 0 {
            kit::add_divider(&list_inner);
        }
        let r = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        r.append(
            &Label::builder()
                .label(&item.name)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-settings-row-title"])
                .build(),
        );
        if !item.keyword.is_empty() {
            r.append(&kit::keycap_badge(&item.keyword));
        }
        let lbl = match item.status {
            ImportStatus::New => "New",
            ImportStatus::Duplicate => "Duplicate",
            ImportStatus::WithoutKeyword => "No keyword",
            ImportStatus::Invalid => "Invalid",
            ImportStatus::OverCap => "Over cap",
        };
        r.append(&kit::note_muted(lbl));
        list_inner.append(&r);
    }
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .min_content_height(css::LIST_MIN_HEIGHT)
        .child(&list_inner)
        .build();
    list_card.append(&scroll);
    body.append(&list_card);

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_cancel = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_cancel.sheets.dismiss()));

    let ctx_apply = ctx.clone();
    let st_apply = status.clone();
    let apply_btn = kit::primary_button("Import", move || {
        let req: Vec<ImportFile<'_>> = files
            .iter()
            .map(|(name, bytes)| ImportFile { name, bytes })
            .collect();
        match ctx_apply.core.import_apply(source, &req) {
            Ok(done) => st_apply(
                &format!(
                    "Imported {} items ({} duplicates skipped).",
                    done.counts.added, done.counts.duplicates
                ),
                false,
            ),
            Err(e) => st_apply(&format!("Import failed: {e}"), true),
        }
        ctx_apply.sheets.dismiss();
    });
    apply_btn.set_sensitive(c.added > 0 || c.without_keyword > 0);
    footer.append(&apply_btn);
    body.append(&footer);

    ctx.sheets.show("Import Preview", &body);
}

fn run_export(ctx: &Rc<SettingsContext>, kind: ExportKind, status: StatusFn) {
    let exported = match ctx.core.export(kind) {
        Ok(e) => e,
        Err(e) => {
            status(&format!("Export failed: {e}"), true);
            return;
        }
    };
    let dialog = FileDialog::builder()
        .title("Save Export")
        .initial_name(&exported.file_name)
        .build();
    dialog.save(Some(&ctx.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let Some(path) = file.path() else { return };
        match fs::write(&path, &exported.bytes) {
            Ok(()) => status(&format!("Saved {}.", path.display()), false),
            Err(e) => status(&format!("Failed to write file: {e}"), true),
        }
    });
}

fn pick_restore_backup(ctx: &Rc<SettingsContext>, status: StatusFn) {
    let dialog = FileDialog::builder().title("Choose Flash Backup").build();
    let ctx_c = ctx.clone();
    dialog.open(Some(&ctx.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let Some(path) = file.path() else { return };
        let name = path
            .file_name()
            .map_or_else(|| "backup".to_owned(), |n| n.to_string_lossy().into_owned());
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                status(&format!("Failed to read backup: {e}"), true);
                return;
            }
        };
        let ctx_k = ctx_c.clone();
        let st_k = status.clone();
        confirm_sheet(
            &ctx_c,
            &format!("Restore backup \u{201C}{name}\u{201D}?"),
            "Flash will save an automatic safety copy of your current data first.",
            "Restore",
            move || {
                match ctx_k.core.backup_restore(&bytes) {
                    Ok(counts) => {
                        st_k(&format!("Backup restored ({} items).", counts.added), false);
                        ctx_k.rebuild_current_page();
                    }
                    Err(e) => st_k(&format!("Restore failed: {e}"), true),
                }
                ctx_k.sheets.dismiss();
            },
        );
    });
}
