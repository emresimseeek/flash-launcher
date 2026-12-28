//! Floating Always-on-Top Quick Checklist HUD (`QuickChecklistOverlay.swift`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, Entry, EventControllerKey, Image, Label,
    Orientation, PolicyType, ScrolledWindow, Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::floating::css;
use crate::monitor;
use crate::notes::glyphs;
use crate::theme;

const MAX_ITEMS: usize = 32;
const MAX_TEXT_LEN: usize = 160;
const STORE_FILE: &str = "quick-checklist.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistItem {
    pub id: String,
    pub text: String,
    pub done: bool,
}

pub struct ChecklistState {
    pub window: Window,
    store_path: PathBuf,
    pub items: RefCell<Vec<ChecklistItem>>,
    body_slot: GtkBox,
}

pub fn load_items(path: &Path) -> Vec<ChecklistItem> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            let text = v.get("text")?.as_str()?.to_owned();
            let id = v
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_owned();
            let done = v.get("done").and_then(|x| x.as_bool()).unwrap_or(false);
            Some(ChecklistItem { id, text, done })
        })
        .take(MAX_ITEMS)
        .collect()
}

pub fn save_items(path: &Path, items: &[ChecklistItem]) {
    let arr: Vec<serde_json::Value> = items
        .iter()
        .map(|it| {
            serde_json::json!({
                "id": it.id,
                "text": it.text,
                "done": it.done,
            })
        })
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&arr) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, json);
    }
}

pub fn build_window(
    app: &Application,
    data_dir: &Path,
    monitor_name: Option<&str>,
    layer_host: bool,
    initial_items: Option<Vec<ChecklistItem>>,
) -> Result<Rc<ChecklistState>, String> {
    let window = Window::builder()
        .application(app)
        .title("Quick Checklist")
        .decorated(false)
        .resizable(false)
        .default_width(css::CL_WIDTH)
        .default_height(css::CL_HEIGHT)
        .css_classes(["flash-float-window"])
        .build();

    if layer_host {
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-checklist-host"));
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);
        window.set_exclusive_zone(-1);
        if let (Some(display), Some(mon)) = (gdk::Display::default(), monitor_name) {
            let info = monitor::resolve_monitor(&display, Some(mon))?;
            window.set_monitor(Some(&info.monitor));
            window.set_default_size(info.out_width, info.out_height);
        }
    }

    let store_path = data_dir.join(STORE_FILE);
    let items = initial_items.unwrap_or_else(|| load_items(&store_path));

    let shell = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .width_request(css::CL_WIDTH)
        .height_request(css::CL_HEIGHT)
        .css_classes(["flash-float-shell", "flash-cl-card"])
        .build();
    let body_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::CL_ROW_GAP as i32)
        .vexpand(true)
        .build();
    shell.append(&body_slot);

    if layer_host {
        shell.set_halign(Align::Center);
        shell.set_valign(Align::Center);
        let holder = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        holder.append(&shell);
        window.set_child(Some(&holder));
    } else {
        window.set_child(Some(&shell));
    }

    let st = Rc::new(ChecklistState {
        window: window.clone(),
        store_path,
        items: RefCell::new(items),
        body_slot,
    });
    st.render();

    let keys = EventControllerKey::new();
    let w = window.clone();
    keys.connect_key_pressed(move |_, k, _, _| {
        if k == gdk::Key::Escape {
            w.close();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);

    Ok(st)
}

impl ChecklistState {
    pub fn render(self: &Rc<Self>) {
        while let Some(c) = self.body_slot.first_child() {
            self.body_slot.remove(&c);
        }
        let p = theme::current_palette();
        let items = self.items.borrow();
        let done_count = items.iter().filter(|i| i.done).count();
        let total = items.len();
        let all_done = total > 0 && done_count == total;

        // Header
        let head = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::CL_ITEM_GAP as i32)
            .height_request(css::CL_HEADER_H as i32)
            .valign(Align::Center)
            .build();
        head.append(
            &Label::builder()
                .label(format!("Checklist  {done_count}/{total}"))
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-cl-title"])
                .build(),
        );
        let close = Button::builder()
            .css_classes(["flash-cl-icon-btn"])
            .tooltip_text("Close")
            .build();
        let x_img = Image::builder()
            .pixel_size(11)
            .width_request(11)
            .height_request(11)
            .build();
        if let Some(tex) = crate::settings::icons::ui_glyph_texture("x", p.text_secondary, 1.0, 11)
        {
            x_img.set_paintable(Some(&tex));
        }
        close.set_child(Some(&x_img));
        {
            let w = self.window.clone();
            close.connect_clicked(move |_| w.close());
        }
        head.append(&close);
        self.body_slot
            .append(&WindowHandle::builder().child(&head).build());

        // Progress bar
        let frac = if total == 0 {
            0.0
        } else {
            done_count as f64 / total as f64
        };
        let track = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .height_request(css::CL_PROGRESS_H as i32)
            .hexpand(true)
            .css_classes(["flash-cl-progress-track"])
            .build();
        let fill_w = ((css::CL_WIDTH as f64 - css::CL_PADDING * 2.0) * frac).round() as i32;
        if fill_w > 0 {
            track.append(
                &GtkBox::builder()
                    .width_request(fill_w)
                    .height_request(css::CL_PROGRESS_H as i32)
                    .css_classes(if all_done {
                        vec!["flash-cl-progress-fill", "done"]
                    } else {
                        vec!["flash-cl-progress-fill"]
                    })
                    .build(),
            );
        }
        self.body_slot.append(&track);

        // Input row
        let input_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::CL_ITEM_GAP as i32)
            .build();
        let entry = Entry::builder()
            .placeholder_text("Add checklist item\u{2026}")
            .has_frame(false)
            .hexpand(true)
            .css_classes(["flash-cl-input"])
            .build();
        let add_btn = Button::builder()
            .label("Add")
            .width_request(44)
            .css_classes(["flash-cl-btn"])
            .build();
        {
            let st_c = self.clone();
            let e_c = entry.clone();
            entry.connect_activate(move |_| st_c.add_item(&e_c.text()));
        }
        {
            let st_c = self.clone();
            let e_c = entry.clone();
            add_btn.connect_clicked(move |_| st_c.add_item(&e_c.text()));
        }
        input_row.append(&entry);
        input_row.append(&add_btn);
        self.body_slot.append(&input_row);

        // Items list
        let list = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::CL_ITEM_GAP as i32)
            .build();
        if items.is_empty() {
            list.append(
                &Label::builder()
                    .label("No items yet")
                    .halign(Align::Center)
                    .margin_top(24)
                    .css_classes(["flash-wc-meta"])
                    .build(),
            );
        } else {
            for (idx, it) in items.iter().enumerate() {
                let row = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(css::CL_ITEM_GAP as i32)
                    .height_request(css::CL_ROW_H as i32)
                    .valign(Align::Center)
                    .css_classes(["flash-cl-row"])
                    .build();
                let chk = Button::builder()
                    .width_request(20)
                    .height_request(20)
                    .css_classes(["flash-cl-icon-btn"])
                    .build();
                let c_img = Image::builder()
                    .pixel_size(14)
                    .width_request(14)
                    .height_request(14)
                    .build();
                let (gn, gc) = if it.done {
                    ("check-circle", p.status_success)
                } else {
                    ("circle", p.text_secondary)
                };
                if let Some(tex) = glyphs::glyph(gn, gc, 1.0, 14) {
                    c_img.set_paintable(Some(&tex));
                }
                chk.set_child(Some(&c_img));
                {
                    let st_c = self.clone();
                    chk.connect_clicked(move |_| st_c.toggle_idx(idx));
                }
                row.append(&chk);

                let lbl = Label::builder()
                    .label(&it.text)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(if it.done {
                        vec!["flash-cl-row-text", "done"]
                    } else {
                        vec!["flash-cl-row-text"]
                    })
                    .build();
                if it.done {
                    let attrs = gtk4::pango::AttrList::new();
                    attrs.insert(gtk4::pango::AttrInt::new_strikethrough(true));
                    lbl.set_attributes(Some(&attrs));
                }
                row.append(&lbl);

                let del = Button::builder()
                    .width_request(20)
                    .height_request(20)
                    .css_classes(["flash-cl-icon-btn"])
                    .build();
                let d_img = Image::builder()
                    .pixel_size(10)
                    .width_request(10)
                    .height_request(10)
                    .build();
                if let Some(tex) =
                    crate::settings::icons::ui_glyph_texture("x", p.text_tertiary, 1.0, 10)
                {
                    d_img.set_paintable(Some(&tex));
                }
                del.set_child(Some(&d_img));
                {
                    let st_c = self.clone();
                    del.connect_clicked(move |_| st_c.remove_idx(idx));
                }
                row.append(&del);
                list.append(&row);
            }
        }
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .child(&list)
            .build();
        self.body_slot.append(&scroll);

        // Footer
        let foot = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::CL_ITEM_GAP as i32)
            .height_request(css::CL_FOOTER_H as i32)
            .valign(Align::Center)
            .build();
        let clear_btn = Button::builder()
            .label("Clear Done")
            .width_request(84)
            .sensitive(done_count > 0)
            .css_classes(["flash-cl-btn"])
            .build();
        {
            let st_c = self.clone();
            clear_btn.connect_clicked(move |_| st_c.clear_done());
        }
        foot.append(&clear_btn);
        foot.append(&GtkBox::builder().hexpand(true).build());
        let copy_btn = Button::builder()
            .label("Copy")
            .width_request(74)
            .css_classes(["flash-cl-btn"])
            .build();
        {
            let md: String = items
                .iter()
                .map(|i| format!("- [{}] {}", if i.done { "x" } else { " " }, i.text))
                .collect::<Vec<_>>()
                .join("\n");
            copy_btn.connect_clicked(move |_| {
                if let Some(d) = gdk::Display::default() {
                    d.clipboard().set_text(&md);
                }
            });
        }
        foot.append(&copy_btn);
        self.body_slot.append(&foot);
    }

    fn add_item(self: &Rc<Self>, raw: &str) {
        let trimmed: String = raw.trim().chars().take(MAX_TEXT_LEN).collect();
        if trimmed.is_empty() || self.items.borrow().len() >= MAX_ITEMS {
            return;
        }
        let id = format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        self.items.borrow_mut().push(ChecklistItem {
            id,
            text: trimmed,
            done: false,
        });
        save_items(&self.store_path, &self.items.borrow());
        self.render();
    }

    fn toggle_idx(self: &Rc<Self>, idx: usize) {
        if let Some(it) = self.items.borrow_mut().get_mut(idx) {
            it.done = !it.done;
        }
        save_items(&self.store_path, &self.items.borrow());
        self.render();
    }

    fn remove_idx(self: &Rc<Self>, idx: usize) {
        if idx < self.items.borrow().len() {
            self.items.borrow_mut().remove(idx);
        }
        save_items(&self.store_path, &self.items.borrow());
        self.render();
    }

    fn clear_done(self: &Rc<Self>) {
        self.items.borrow_mut().retain(|i| !i.done);
        save_items(&self.store_path, &self.items.borrow());
        self.render();
    }
}
