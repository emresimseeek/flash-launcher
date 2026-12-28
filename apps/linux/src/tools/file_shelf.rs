//! Floating drag-and-drop File Shelf (`FileShelfPanel.swift`, `FileShelfModel.swift`).
//! Supports drag-and-drop in (`gdk::FileList`), drag-out (`DragSource`), 64-item cap, deduplication,
//! Copy Paths, Open All, and Remove. Never logs file paths or filenames.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, DragSource, DropTarget, EventControllerKey,
    FileDialog, Label, Orientation, PolicyType, ScrolledWindow, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::actions;
use crate::panel::with_app_state;
use crate::tools::helpers::{copy_to_clipboard, format_bytes};

/// `FileShelfMetrics.swift`.
const MAX_ITEMS: usize = 64;
const PANEL_W: i32 = 340;
const PANEL_H: i32 = 400;
const SCREEN_MARGIN: i32 = 24;
const PAD_H: i32 = 12;
const PAD_V: i32 = 8;
const GAP: i32 = 6;

#[derive(Debug, Clone)]
pub struct ShelfItem {
    pub path: PathBuf,
    pub display_name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

impl ShelfItem {
    fn from_path(path: PathBuf) -> Option<Self> {
        let meta = std::fs::metadata(&path).ok()?;
        let is_dir = meta.is_dir();
        let size_bytes = if is_dir { 0 } else { meta.len() };
        let display_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Some(Self {
            path,
            display_name,
            size_bytes,
            is_dir,
        })
    }

    fn size_label(&self) -> String {
        if self.is_dir {
            "Folder".to_owned()
        } else {
            format_bytes(self.size_bytes)
        }
    }
}

pub struct FileShelfWindow {
    window: Window,
    summary_label: Label,
    list_box: GtkBox,
    drop_area: GtkBox,
    items: RefCell<Vec<ShelfItem>>,
}

impl FileShelfWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = Window::builder()
            .application(app)
            .title("File Shelf")
            .decorated(false)
            .resizable(false)
            .default_width(PANEL_W)
            .default_height(PANEL_H)
            .css_classes(["flash-tool-window"])
            .build();
        window.init_layer_shell();
        window.set_layer(Layer::Top);
        window.set_namespace(Some("flash-file-shelf"));
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        window.set_anchor(Edge::Right, true);
        window.set_margin(Edge::Right, SCREEN_MARGIN);
        window.set_exclusive_zone(0);

        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(GAP)
            .width_request(PANEL_W)
            .height_request(PANEL_H)
            .css_classes(["flash-tool-shell"])
            .build();
        shell.set_margin_top(PAD_V);
        shell.set_margin_bottom(PAD_V);
        shell.set_margin_start(PAD_H);
        shell.set_margin_end(PAD_H);

        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(GAP)
            .height_request(40) // FileShelfMetrics.headerHeight
            .valign(Align::Center)
            .build();
        header.append(
            &Label::builder()
                .label("File Shelf")
                .css_classes(["flash-tool-title"])
                .build(),
        );
        let summary_label = Label::builder()
            .label("Empty")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-tool-subtitle"])
            .build();
        header.append(&summary_label);
        let add_btn = Button::builder()
            .label("+")
            .tooltip_text("Add files")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        header.append(&add_btn);
        header.append(&close_btn);
        shell.append(&header);

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(GAP)
            .vexpand(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&list_box)
            .build();

        let drop_area = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .vexpand(true)
            .css_classes(["flash-tool-drop"])
            .build();
        drop_area.append(&scroll);
        shell.append(&drop_area);

        let footer = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(GAP)
            .homogeneous(true)
            .build();
        let copy_btn = Button::builder()
            .label("Copy Paths")
            .css_classes(["flash-tool-btn"])
            .build();
        let open_btn = Button::builder()
            .label("Open All")
            .css_classes(["flash-tool-btn", "accent"])
            .build();
        let clear_btn = Button::builder()
            .label("Clear")
            .css_classes(["flash-tool-btn", "danger"])
            .build();
        footer.append(&copy_btn);
        footer.append(&open_btn);
        footer.append(&clear_btn);
        shell.append(&footer);

        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            summary_label,
            list_box,
            drop_area: drop_area.clone(),
            items: RefCell::new(Vec::new()),
        });
        st.render();

        let drop = DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let da_in = drop_area.clone();
        drop.connect_enter(move |_, _, _| {
            da_in.add_css_class("active");
            gdk::DragAction::COPY
        });
        let da_out = drop_area.clone();
        drop.connect_leave(move |_| da_out.remove_css_class("active"));
        let da_drop = drop_area.clone();
        drop.connect_drop(move |_, value, _, _| {
            da_drop.remove_css_class("active");
            if let Ok(list) = value.get::<gdk::FileList>() {
                let paths: Vec<PathBuf> =
                    list.files().into_iter().filter_map(|f| f.path()).collect();
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.file_shelf.as_ref() {
                        w.add_paths(paths);
                    }
                });
                return true;
            }
            false
        });
        drop_area.add_controller(drop);

        let win_dlg = window.clone();
        add_btn.connect_clicked(move |_| {
            let dlg = FileDialog::builder().title("Add to File Shelf").build();
            dlg.open_multiple(Some(&win_dlg), gio::Cancellable::NONE, |res| {
                if let Ok(models) = res {
                    let mut paths = Vec::new();
                    for i in 0..models.n_items() {
                        if let Some(obj) = models.item(i)
                            && let Ok(f) = obj.downcast::<gio::File>()
                            && let Some(p) = f.path()
                        {
                            paths.push(p);
                        }
                    }
                    with_app_state(move |app_st| {
                        if let Some(w) = app_st.tools.file_shelf.as_ref() {
                            w.add_paths(paths);
                        }
                    });
                }
            });
        });

        copy_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.file_shelf.as_ref() {
                    let joined = w
                        .items
                        .borrow()
                        .iter()
                        .map(|it| it.path.to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !joined.is_empty() {
                        copy_to_clipboard(&joined);
                    }
                }
            });
        });

        open_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.file_shelf.as_ref() {
                    for it in w.items.borrow().iter() {
                        let _ = actions::spawn_xdg_open_url(&it.path.to_string_lossy());
                    }
                }
            });
        });

        clear_btn.connect_clicked(|_| {
            with_app_state(|app_st| {
                if let Some(w) = app_st.tools.file_shelf.as_ref() {
                    w.items.borrow_mut().clear();
                    w.render();
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_file_shelf());
        });

        let key = EventControllerKey::new();
        key.connect_key_pressed(|_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                with_app_state(|app_st| app_st.tools.close_file_shelf());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                app_st.tools.file_shelf = None;
            });
            glib::Propagation::Proceed
        });

        window.present();
        st
    }

    pub fn add_paths(&self, paths: Vec<PathBuf>) {
        let mut items = self.items.borrow_mut();
        let mut seen: HashSet<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
        for p in paths {
            if items.len() >= MAX_ITEMS {
                break;
            }
            let norm = std::fs::canonicalize(&p).unwrap_or(p);
            if seen.contains(&norm) {
                continue;
            }
            if let Some(item) = ShelfItem::from_path(norm.clone()) {
                seen.insert(norm);
                items.push(item);
            }
        }
        drop(items);
        self.render();
    }

    fn render(&self) {
        while let Some(c) = self.list_box.first_child() {
            self.list_box.remove(&c);
        }
        let items = self.items.borrow();
        if items.is_empty() {
            self.summary_label.set_text("Empty");
            self.drop_area.remove_css_class("active");
            self.list_box.append(
                &Label::builder()
                    .label("Drop files here to stage and drag them elsewhere")
                    .xalign(0.5)
                    .wrap(true)
                    .vexpand(true)
                    .valign(Align::Center)
                    .css_classes(["flash-tool-muted"])
                    .build(),
            );
            return;
        }
        let total: u64 = items.iter().map(|i| i.size_bytes).sum();
        let noun = if items.len() == 1 { "item" } else { "items" };
        self.summary_label.set_text(&if total == 0 {
            format!("{} {noun}", items.len())
        } else {
            format!("{} {noun} · {}", items.len(), format_bytes(total))
        });

        for (idx, it) in items.iter().enumerate() {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(GAP)
                .height_request(40) // FileShelfMetrics.rowHeight
                .valign(Align::Center)
                .css_classes(["flash-tool-row"])
                .build();
            let drag = DragSource::builder().actions(gdk::DragAction::COPY).build();
            let drag_path = it.path.clone();
            drag.connect_prepare(move |_, _, _| {
                let file = gio::File::for_path(&drag_path);
                let list = gdk::FileList::from_array(&[file]);
                Some(gdk::ContentProvider::for_value(&list.to_value()))
            });
            row.add_controller(drag);

            row.append(
                &Label::builder()
                    .label(&it.display_name)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk4::pango::EllipsizeMode::Middle)
                    .css_classes(["flash-tool-title"])
                    .build(),
            );
            row.append(
                &Label::builder()
                    .label(it.size_label())
                    .width_request(64) // FileShelfMetrics.sizeColumnWidth
                    .xalign(1.0)
                    .css_classes(["flash-tool-mono"])
                    .build(),
            );
            let rm = Button::builder()
                .label("\u{2715}")
                .width_request(20) // FileShelfMetrics.rowRemoveSize
                .height_request(20)
                .css_classes(["flash-tool-btn", "icon"])
                .build();
            rm.connect_clicked(move |_| {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.file_shelf.as_ref() {
                        let mut list = w.items.borrow_mut();
                        if idx < list.len() {
                            list.remove(idx);
                        }
                        drop(list);
                        w.render();
                    }
                });
            });
            row.append(&rm);
            self.list_box.append(&row);
        }
    }

    pub fn close(&self) {
        self.window.close();
    }
}
