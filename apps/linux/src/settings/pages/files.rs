//! Files page matching `FilesPage.swift` (omits macOS-only Full Disk Access).

use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, FileDialog, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;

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

    // File Search index status
    let (idx_sec, idx_card) = kit::section("File Search");
    let (status_text, is_truncated) = match ctx.core.index_status() {
        Ok(st) => (
            format!("{} files and folders indexed", st.entries),
            st.flags & flash_core::plugins::files::INDEX_FLAG_TRUNCATED != 0,
        ),
        Err(_) => ("File index status unavailable".to_owned(), false),
    };
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let btn = kit::button("Refresh Files", move || match ctx_c.core.index_scan() {
            Ok(()) => {
                err_c(None);
                ctx_c.rebuild_current_page();
            }
            Err(e) => err_c(Some(e.to_string())),
        });
        let desc = if is_truncated {
            Some("File index reached its maximum limit. Exclude large folders to index more files.")
        } else {
            None
        };
        kit::card_row(&idx_card, &status_text, desc, true, &btn);
    }
    stack.append(&idx_sec);

    // Folders (`files.roots`)
    let (roots_sec, roots_card) = kit::section("Folders");
    let roots = ctx.store.get_string_list("files.roots");
    for root in &roots {
        let ctx_c = ctx.clone();
        let r_c = root.clone();
        let err_c = set_error.clone();
        let rm = kit::button("Remove", move || {
            let mut next = ctx_c.store.get_string_list("files.roots");
            next.retain(|v| v != &r_c);
            match ctx_c.store.set_string_list("files.roots", &next) {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        kit::card_row(&roots_card, root, None, true, &rm);
    }
    {
        if roots_card.first_child().is_some() {
            kit::add_divider(&roots_card);
        }
        let bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::Start)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        bar.append(&kit::button("Add Folder\u{2026}", move || {
            let dialog = FileDialog::builder()
                .title("Choose Folder to Index")
                .build();
            let ctx_d = ctx_c.clone();
            let err_d = err_c.clone();
            dialog.select_folder(Some(&ctx_c.window), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else { return };
                let Some(path) = file.path() else { return };
                let val = path.to_string_lossy().into_owned();
                let mut next = ctx_d.store.get_string_list("files.roots");
                if !next.contains(&val) {
                    next.push(val);
                }
                match ctx_d.store.set_string_list("files.roots", &next) {
                    Ok(()) => {
                        err_d(None);
                        ctx_d.rebuild_current_page();
                    }
                    Err(e) => err_d(Some(e)),
                }
            });
        }));
        roots_card.append(&bar);
    }
    stack.append(&roots_sec);

    // Skipped folder names (`files.skip`)
    let (skip_sec, skip_card) = kit::section("Skipped folder names");
    let skip_names = ctx.store.get_string_list("files.skip");
    for name in &skip_names {
        let ctx_c = ctx.clone();
        let n_c = name.clone();
        let err_c = set_error.clone();
        let rm = kit::button("Remove", move || {
            let mut next = ctx_c.store.get_string_list("files.skip");
            next.retain(|v| v != &n_c);
            match ctx_c.store.set_string_list("files.skip", &next) {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        kit::card_row(&skip_card, name, None, true, &rm);
    }
    {
        if skip_card.first_child().is_some() {
            kit::add_divider(&skip_card);
        }
        let add_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .css_classes(["flash-settings-row", "compact"])
            .build();
        let ed = kit::entry("Folder name", "", 0);
        ed.set_hexpand(true);
        let ctx_c = ctx.clone();
        let ed_c = ed.clone();
        let err_c = set_error.clone();
        let add_btn = kit::button("Add", move || {
            let val = ed_c.text().trim().to_owned();
            if val.is_empty() {
                return;
            }
            let mut next = ctx_c.store.get_string_list("files.skip");
            if !next.contains(&val) {
                next.push(val);
            }
            match ctx_c.store.set_string_list("files.skip", &next) {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e)),
            }
        });
        add_row.append(&ed);
        add_row.append(&add_btn);
        skip_card.append(&add_row);
    }
    stack.append(&skip_sec);

    // Excluded (`files.exclude`)
    let (exc_sec, exc_card) = kit::section("Excluded");
    let excluded = ctx.store.get_string_list("files.exclude");
    if excluded.is_empty() {
        let empty = GtkBox::builder()
            .css_classes(["flash-settings-row"])
            .build();
        empty.append(&kit::note_muted(
            "Flash skips these files and folders in search.",
        ));
        exc_card.append(&empty);
    } else {
        for path in &excluded {
            let ctx_c = ctx.clone();
            let p_c = path.clone();
            let err_c = set_error.clone();
            let rm = kit::button("Remove", move || {
                let mut next = ctx_c.store.get_string_list("files.exclude");
                next.retain(|v| v != &p_c);
                match ctx_c.store.set_string_list("files.exclude", &next) {
                    Ok(()) => {
                        err_c(None);
                        ctx_c.rebuild_current_page();
                    }
                    Err(e) => err_c(Some(e)),
                }
            });
            kit::card_row(&exc_card, path, None, true, &rm);
        }
    }
    stack.append(&exc_sec);

    // Skip hidden folders
    let hidden_card = kit::card();
    {
        let skip_hidden = ctx.store.get_bool("files.skip_hidden");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(skip_hidden, move |val| {
            err_c(ctx_c.store.set_bool("files.skip_hidden", val).err());
        });
        kit::card_row(&hidden_card, "Skip hidden folders", None, true, &sw);
    }
    stack.append(&hidden_card);
    stack.append(&error_slot);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}
