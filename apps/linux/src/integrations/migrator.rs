//! 30-Second Full Migrator dialog (`migrator.open`):
//! choose file via `gtk4::FileDialog`, run dry-run preview off the GTK thread, display summary
//! counts and conflicts, then apply atomically on explicit confirmation.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, FileDialog, Label, Orientation, PolicyType,
    ScrolledWindow, Window,
};

/// Decoded dry-run preview summary returned by `core.migrator_command_json({"op":"preview",...})`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigratorPreviewSummary {
    pub format_label: String,
    pub snippets: usize,
    pub quicklinks: usize,
    pub aliases: usize,
    pub hotkeys: usize,
    pub layouts: usize,
    pub conflicts: usize,
    pub warnings: Vec<String>,
}

/// Parses a `preview` JSON response from `Core::migrator_command_json`.
pub fn parse_preview_summary(raw: &str) -> Result<MigratorPreviewSummary, String> {
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid preview response: {e}"))?;
    let format_label = val
        .get("format_label")
        .or_else(|| val.get("formatLabel"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Detected Archive")
        .to_owned();
    let counts = val.get("counts").unwrap_or(&val);
    let get_u = |k: &str| {
        counts
            .get(k)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize
    };
    let conflicts = val
        .get("conflicts")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.len())
        .unwrap_or_else(|| get_u("conflicts"));
    let warnings = val
        .get("warnings")
        .and_then(serde_json::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(MigratorPreviewSummary {
        format_label,
        snippets: get_u("snippets"),
        quicklinks: get_u("quicklinks"),
        aliases: get_u("aliases"),
        hotkeys: get_u("hotkeys"),
        layouts: get_u("window_layouts") + get_u("layouts"),
        conflicts,
        warnings,
    })
}

/// Opens the Migrator window to pick an archive, inspect its dry-run preview, and apply it.
pub fn open_migrator_dialog(app: &Application, core: Arc<Core>) {
    let win = Window::builder()
        .application(app)
        .title("Import & Migrate")
        .default_width(520)
        .default_height(420)
        .modal(false)
        .css_classes(["flash-window"])
        .build();

    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(14)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();

    let heading = Label::builder()
        .label("30-Second Migrator")
        .xalign(0.0)
        .css_classes(["flash-overlay-title"])
        .build();
    let desc = Label::builder()
        .label("Import snippets, quicklinks, aliases, hotkeys, and window layouts from a JSON, ZIP, CSV, or Flash backup archive. Flash shows a dry-run preview before changing anything.")
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-overlay-hint"])
        .build();

    let choose_btn = Button::builder()
        .label("Choose Archive\u{2026}")
        .halign(Align::Start)
        .css_classes(["flash-pill-btn", "primary"])
        .build();

    let preview_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .build();
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .vexpand(true)
        .child(&preview_box)
        .build();

    let status_lbl = Label::builder()
        .label("")
        .xalign(0.0)
        .wrap(true)
        .css_classes(["flash-overlay-hint"])
        .build();

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::End)
        .build();
    let close_btn = Button::builder()
        .label("Close")
        .css_classes(["flash-pill-btn"])
        .build();
    let apply_btn = Button::builder()
        .label("Apply Import")
        .sensitive(false)
        .css_classes(["flash-pill-btn", "primary"])
        .build();
    footer.append(&close_btn);
    footer.append(&apply_btn);

    root.append(&heading);
    root.append(&desc);
    root.append(&choose_btn);
    root.append(&scroll);
    root.append(&status_lbl);
    root.append(&footer);
    win.set_child(Some(&root));

    let chosen_path: Rc<std::cell::RefCell<Option<PathBuf>>> =
        Rc::new(std::cell::RefCell::new(None));

    {
        let w = win.clone();
        close_btn.connect_clicked(move |_| w.close());
    }
    {
        let w = win.clone();
        let core_c = Arc::clone(&core);
        let pbox = preview_box.clone();
        let st = status_lbl.clone();
        let ab = apply_btn.clone();
        let cp = chosen_path.clone();
        choose_btn.connect_clicked(move |_| {
            let dialog = FileDialog::builder()
                .title("Choose Archive to Import")
                .build();
            let core_open = Arc::clone(&core_c);
            let pbox_open = pbox.clone();
            let st_open = st.clone();
            let ab_open = ab.clone();
            let cp_open = cp.clone();
            dialog.open(Some(&w), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else { return };
                let Some(path) = file.path() else { return };
                *cp_open.borrow_mut() = Some(path.clone());
                ab_open.set_sensitive(false);
                st_open.set_text("Scanning archive\u{2026}");
                let req = serde_json::json!({
                    "op": "preview",
                    "path": path.to_string_lossy(),
                    "format": "auto",
                })
                .to_string();
                let core_bg = Arc::clone(&core_open);
                let (tx, rx) = std::sync::mpsc::channel();
                crate::panel::spawn_worker("flash-migrator-prev", move || {
                    let result = core_bg
                        .migrator_command_json(&req)
                        .map_err(|e| format!("Preview failed: {e}"))
                        .and_then(|raw| parse_preview_summary(&raw));
                    let _ = tx.send(result);
                });
                glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
                    match rx.try_recv() {
                        Ok(result) => {
                            while let Some(c) = pbox_open.first_child() {
                                pbox_open.remove(&c);
                            }
                            match result {
                                Ok(summary) => {
                                    render_preview(&pbox_open, &summary);
                                    st_open
                                        .set_text("Dry-run ready. Press Apply Import to proceed.");
                                    ab_open.set_sensitive(true);
                                }
                                Err(msg) => {
                                    st_open.set_text(&msg);
                                }
                            }
                            glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            st_open.set_text("Preview worker ended unexpectedly.");
                            glib::ControlFlow::Break
                        }
                    }
                });
            });
        });
    }
    {
        let core_c = Arc::clone(&core);
        let st = status_lbl.clone();
        let ab = apply_btn.clone();
        let cp = chosen_path;
        apply_btn.connect_clicked(move |_| {
            let Some(path) = cp.borrow().clone() else {
                return;
            };
            ab.set_sensitive(false);
            st.set_text("Applying import\u{2026}");
            let req = serde_json::json!({
                "op": "apply",
                "path": path.to_string_lossy(),
                "format": "auto",
            })
            .to_string();
            let core_bg = Arc::clone(&core_c);
            let st_done = st.clone();
            let ab_done = ab.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            crate::panel::spawn_worker("flash-migrator-apply", move || {
                let msg = match core_bg.migrator_command_json(&req) {
                    Ok(_) => Ok("Import applied successfully.".to_owned()),
                    Err(e) => Err(format!("Import failed: {e}")),
                };
                let _ = tx.send(msg);
            });
            glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
                match rx.try_recv() {
                    Ok(Ok(ok)) => {
                        st_done.set_text(&ok);
                        glib::ControlFlow::Break
                    }
                    Ok(Err(err)) => {
                        st_done.set_text(&err);
                        ab_done.set_sensitive(true);
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        st_done.set_text("Import worker ended unexpectedly.");
                        ab_done.set_sensitive(true);
                        glib::ControlFlow::Break
                    }
                }
            });
        });
    }

    win.present();
}

fn render_preview(box_: &GtkBox, s: &MigratorPreviewSummary) {
    let add_row = |k: &str, v: String| {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .build();
        row.append(
            &Label::builder()
                .label(k)
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-info-key"])
                .build(),
        );
        row.append(
            &Label::builder()
                .label(v)
                .xalign(1.0)
                .css_classes(["flash-info-val"])
                .build(),
        );
        box_.append(&row);
    };
    add_row("Format", s.format_label.clone());
    add_row("Snippets", s.snippets.to_string());
    add_row("Quicklinks", s.quicklinks.to_string());
    add_row("Aliases", s.aliases.to_string());
    add_row("Hotkeys", s.hotkeys.to_string());
    add_row("Window Layouts", s.layouts.to_string());
    if s.conflicts > 0 {
        add_row("Conflicts", s.conflicts.to_string());
    }
    for warn in s.warnings.iter().take(10) {
        box_.append(
            &Label::builder()
                .label(format!("\u{26A0} {warn}"))
                .xalign(0.0)
                .wrap(true)
                .css_classes(["flash-overlay-hint"])
                .build(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_migrator_preview_summary() {
        let raw = r#"{
            "format_label": "Flash Export JSON",
            "counts": {
                "snippets": 12,
                "quicklinks": 4,
                "aliases": 3,
                "hotkeys": 1,
                "window_layouts": 2
            },
            "conflicts": [{"kind": "snippet"}],
            "warnings": ["Skipped duplicate keyword"]
        }"#;
        let s = parse_preview_summary(raw).unwrap();
        assert_eq!(s.format_label, "Flash Export JSON");
        assert_eq!(s.snippets, 12);
        assert_eq!(s.quicklinks, 4);
        assert_eq!(s.layouts, 2);
        assert_eq!(s.conflicts, 1);
        assert_eq!(s.warnings.len(), 1);
    }
}
