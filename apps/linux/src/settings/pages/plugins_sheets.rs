//! Plugin trust review sheet and Git fetch sheet for Settings > Plugins.
//! Matches `PluginReviewSheet.swift` and `GitFetchSheet.swift`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::abi::{
    REVIEW_FLAG_ADDED, REVIEW_FLAG_CHANGED, REVIEW_FLAG_REMOVED, REVIEW_FLAG_WARNING, ReviewPart,
};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, PolicyType, ScrolledWindow};

use crate::page_view::render_document_blocks;
use crate::panel::spawn_worker;
use crate::plugins_ui::decoders::{ReviewItemInfo, decode_page_document, decode_plugin_review};
use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;

pub(super) fn load_plugin_help(
    ctx: &Rc<SettingsContext>,
    plugin_id: &str,
    content_box: &GtkBox,
    section: &GtkBox,
    selected_id: &Rc<RefCell<Option<String>>>,
) {
    let core = Arc::clone(&ctx.core);
    let pid = plugin_id.to_owned();
    let pid_w = pid.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    spawn_worker("flash-plugin-help", move || {
        // Core compiles plugin Markdown off the GTK thread so large docs cannot stall settings.
        let doc = core
            .plugin_help(&pid_w)
            .ok()
            .map(|raw| decode_page_document(&raw));
        let _ = tx.send(doc);
    });
    let box_c = content_box.clone();
    let sec_c = section.clone();
    let sel_c = selected_id.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
        match rx.try_recv() {
            Ok(Some(doc)) if !doc.runs.is_empty() => {
                if sel_c.borrow().as_deref() == Some(pid.as_str()) {
                    while let Some(c) = box_c.first_child() {
                        box_c.remove(&c);
                    }
                    let _ = render_document_blocks(&box_c, &doc);
                    sec_c.set_visible(true);
                }
                glib::ControlFlow::Break
            }
            Ok(_) | Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        }
    });
}

pub(super) fn open_folder_review(
    ctx: &Rc<SettingsContext>,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    let dialog = gtk4::FileDialog::builder()
        .title("Choose Plugin Folder")
        .modal(true)
        .build();
    let ctx_c = ctx.clone();
    let err_c = set_error.clone();
    dialog.select_folder(
        Some(&ctx.window),
        gtk4::gio::Cancellable::NONE,
        move |res| {
            let Ok(folder) = res else {
                return;
            };
            let Some(path) = folder.path() else {
                return;
            };
            start_review(&ctx_c, path.to_string_lossy().into_owned(), &err_c);
        },
    );
}

pub(super) fn start_review(
    ctx: &Rc<SettingsContext>,
    folder: String,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    let core = Arc::clone(&ctx.core);
    let folder_w = folder.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    spawn_worker("flash-plugin-review", move || {
        let res = core
            .plugin_review(&folder_w)
            .map(|raw| decode_plugin_review(&raw))
            .map_err(|e| e.to_string());
        let _ = tx.send(res);
    });
    let ctx_c = ctx.clone();
    let err_c = set_error.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
        match rx.try_recv() {
            Ok(Ok(items)) => {
                show_review_sheet(&ctx_c, folder.clone(), items);
                glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                err_c(Some(e));
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

fn show_review_sheet(ctx: &Rc<SettingsContext>, folder: String, items: Vec<ReviewItemInfo>) {
    let title = items
        .iter()
        .find(|i| i.part == ReviewPart::Title)
        .map_or("Review Plugin", |i| i.text.as_str())
        .to_owned();
    let hash = items
        .iter()
        .find(|i| i.part == ReviewPart::Hash)
        .map(|i| i.text.clone())
        .unwrap_or_default();
    let confirm_label = items
        .iter()
        .find(|i| i.part == ReviewPart::Confirm)
        .map_or("Install", |i| i.text.as_str())
        .to_owned();

    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(
        "Review requested capabilities before installing.",
    ));
    let list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .build();
    for item in items.iter().filter(|i| {
        !matches!(
            i.part,
            ReviewPart::Title | ReviewPart::Hash | ReviewPart::Confirm
        )
    }) {
        let row = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(1)
            .build();
        let badge = if item.flags & REVIEW_FLAG_ADDED != 0 {
            " (Added)"
        } else if item.flags & REVIEW_FLAG_REMOVED != 0 {
            " (Removed)"
        } else if item.flags & REVIEW_FLAG_CHANGED != 0 {
            " (Changed)"
        } else {
            ""
        };
        if !item.label.is_empty() {
            row.append(
                &Label::builder()
                    .label(format!("{}{badge}", item.label))
                    .xalign(0.0)
                    .css_classes(["flash-settings-row-title"])
                    .build(),
            );
        }
        if item.flags & REVIEW_FLAG_WARNING != 0 {
            row.append(&kit::note_error(&item.text));
        } else {
            row.append(&kit::note_muted(&item.text));
        }
        list.append(&row);
    }
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .min_content_height(200)
        .max_content_height(260)
        .child(&list)
        .build();
    body.append(&scroll);
    body.append(&kit::note_muted(
        "Community plugins execute locally with your user privileges. Only install plugins from sources you trust.",
    ));
    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_cancel = ctx.clone();
    footer.append(&kit::primary_button("Cancel", move || {
        ctx_cancel.sheets.dismiss();
    }));
    // Confirm is intentionally secondary so Return cannot accidentally approve a plugin.
    let ctx_ok = ctx.clone();
    let has_hash = !hash.is_empty();
    let confirm_btn = kit::button(&confirm_label, move || {
        let core = Arc::clone(&ctx_ok.core);
        let f = folder.clone();
        let h = hash.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_worker("flash-plugin-approve", move || {
            let res = core.plugin_approve(&f, &h).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        let ctx_done = ctx_ok.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
            match rx.try_recv() {
                Ok(res) => {
                    ctx_done.sheets.dismiss();
                    if res.is_ok() {
                        ctx_done.rebuild_current_page();
                    }
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    });
    confirm_btn.set_sensitive(has_hash);
    footer.append(&confirm_btn);
    body.append(&footer);
    ctx.sheets.show(&title, &body);
}

pub(super) fn show_git_fetch_sheet(
    ctx: &Rc<SettingsContext>,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(
        "Enter an https:// Git repository URL. Flash will clone it into a staging folder and show you its permissions before installing.",
    ));
    let ed = kit::entry("https://github.com/owner/plugin.git", "", 0);
    body.append(&ed);
    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_cancel = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_cancel.sheets.dismiss()));
    let ctx_ok = ctx.clone();
    let err_ok = set_error.clone();
    footer.append(&kit::primary_button("Fetch & Review", move || {
        let url = ed.text().trim().to_owned();
        if url.is_empty() {
            return;
        }
        ctx_ok.sheets.dismiss();
        fetch_git_and_review(&ctx_ok, url, &err_ok);
    }));
    body.append(&footer);
    ctx.sheets.show("Install Plugin from Git", &body);
}

pub(super) fn fetch_git_and_review(
    ctx: &Rc<SettingsContext>,
    url: String,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    let core = Arc::clone(&ctx.core);
    let (tx, rx) = std::sync::mpsc::channel();
    spawn_worker("flash-plugin-git", move || {
        let res = core.plugin_git_fetch(&url).map_err(|e| e.to_string());
        let _ = tx.send(res);
    });
    let ctx_c = ctx.clone();
    let err_c = set_error.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
        match rx.try_recv() {
            Ok(Ok(path)) if path.is_empty() => {
                err_c(Some("Plugin is already up to date.".to_owned()));
                glib::ControlFlow::Break
            }
            Ok(Ok(path)) => {
                start_review(&ctx_c, path, &err_c);
                glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                err_c(Some(e));
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}
