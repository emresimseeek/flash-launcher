//! Visual Window Switcher (`VisualSwitcherOverlay.swift`, `VisualSwitcherModel.swift`).
//! Uses `hypr_windows::query_clients()` for the window list, binds `ext_foreign_toplevel_list_v1`
//! once on a worker thread to resolve identifiers for `grim -T <id>` thumbnails when available, and
//! falls back cleanly to XDG app icons. Supports Turkish-safe search folding (`İ`/`ı`/`I` -> `i`),
//! Alt-Tab 2nd-slot default selection, arrows/Tab, and `1..9` quick jump.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, Entry, EventControllerKey, FlowBox, Image, Label,
    Orientation, Picture, PolicyType, ScrolledWindow, Window,
};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle, event_created_child};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};

use crate::desktop;
use crate::hypr_windows::{self, HyprClient};
use crate::panel::{spawn_worker, with_app_state};
use crate::tools::helpers::{build_tool_window, find_program, run_command_bounded};

/// `VisualSwitcherMetrics.swift`.
const CARD_W: i32 = 224;
const CARD_H: i32 = 128;
const CARD_GAP: u32 = 12;
const PANEL_PAD: i32 = 16;
const PANEL_MIN_W: i32 = 500;
const PANEL_MAX_W: i32 = 964;
const SECTION_GAP: i32 = 12;
const ICON_SIZE: i32 = 36;
const MAX_COLS: usize = 4;
const MAX_THUMB_BYTES: usize = 512 * 1024;
const MAX_THUMB_COUNT: usize = 12;
const THUMB_TIMEOUT: Duration = Duration::from_millis(800);

#[derive(Debug, Clone)]
pub struct SwitcherCard {
    pub address: String,
    pub app_name: String,
    pub icon_name: String,
    pub title: String,
    pub width: i32,
    pub height: i32,
    pub display_index: i64,
    pub is_frontmost: bool,
    pub thumb_jpeg: Option<Vec<u8>>,
}

impl SwitcherCard {
    fn effective_title(&self) -> &str {
        let t = self.title.trim();
        if t.is_empty() { &self.app_name } else { t }
    }
}

/// Turkish/Unicode diacritic- and case-insensitive folding (`VisualSwitcherModel.normalizeForSearch`).
pub fn normalize_search(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'İ' | 'ı' | 'I' | 'i' => out.push('i'),
            'Ğ' | 'ğ' => out.push('g'),
            'Ü' | 'ü' => out.push('u'),
            'Ş' | 'ş' => out.push('s'),
            'Ö' | 'ö' => out.push('o'),
            'Ç' | 'ç' => out.push('c'),
            c => {
                for lower in c.to_lowercase() {
                    out.push(lower);
                }
            }
        }
    }
    out.trim().to_owned()
}

pub fn filter_cards(all: &[SwitcherCard], query: &str) -> Vec<usize> {
    let norm = normalize_search(query);
    if norm.is_empty() {
        return (0..all.len()).collect();
    }
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    all.iter()
        .enumerate()
        .filter(|(_, c)| {
            let hay = normalize_search(&format!("{} {}", c.app_name, c.title));
            tokens.iter().all(|t| hay.contains(t))
        })
        .map(|(i, _)| i)
        .collect()
}

#[derive(Default)]
struct ToplevelEntry {
    identifier: String,
    app_id: String,
    title: String,
}

#[derive(Default)]
struct ToplevelCollector {
    handles: Vec<(ExtForeignToplevelHandleV1, ToplevelEntry)>,
    list: Option<ExtForeignToplevelListV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for ToplevelCollector {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "ext_foreign_toplevel_list_v1"
        {
            state.list =
                Some(registry.bind::<ExtForeignToplevelListV1, _, _>(name, version.min(1), qh, ()));
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for ToplevelCollector {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            state.handles.push((toplevel, ToplevelEntry::default()));
        }
    }

    event_created_child!(ToplevelCollector, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for ToplevelCollector {
    fn event(
        state: &mut Self,
        proxy: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, entry)) = state.handles.iter_mut().find(|(h, _)| h == proxy) else {
            return;
        };
        match event {
            ext_foreign_toplevel_handle_v1::Event::Identifier { identifier } => {
                entry.identifier = identifier;
            }
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                entry.app_id = app_id;
            }
            ext_foreign_toplevel_handle_v1::Event::Title { title } => {
                entry.title = title;
            }
            _ => {}
        }
    }
}

fn query_foreign_toplevel_ids() -> Vec<ToplevelEntry> {
    let Ok(conn) = Connection::connect_to_env() else {
        return Vec::new();
    };
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let _registry = conn.display().get_registry(&qh, ());
    let mut state = ToplevelCollector::default();
    if queue.roundtrip(&mut state).is_err() {
        return Vec::new();
    }
    if state.list.is_none() {
        return Vec::new();
    }
    let _ = queue.roundtrip(&mut state);
    if let Some(list) = state.list.take() {
        list.stop();
        list.destroy();
    }
    state
        .handles
        .into_iter()
        .map(|(h, entry)| {
            h.destroy();
            entry
        })
        .filter(|e| !e.identifier.is_empty())
        .collect()
}

fn collect_cards_with_thumbs() -> Vec<SwitcherCard> {
    let clients: Vec<HyprClient> = hypr_windows::query_clients();
    let entries = desktop::scan_applications();
    let lookup = hypr_windows::build_app_lookup(&entries);

    let mut mapped: Vec<HyprClient> = clients
        .into_iter()
        .filter(|c| c.mapped && (!c.class.is_empty() || !c.initial_class.is_empty()))
        .collect();
    mapped.sort_by_key(|c| c.focus_history_id);

    let can_grim = find_program("grim").is_some();
    let toplevels = if can_grim {
        query_foreign_toplevel_ids()
    } else {
        Vec::new()
    };
    let mut used_ids: HashMap<String, bool> = HashMap::new();

    let mut cards = Vec::with_capacity(mapped.len());
    for (idx, c) in mapped.into_iter().enumerate() {
        let key_cls = if !c.class.is_empty() {
            &c.class
        } else {
            &c.initial_class
        };
        let lower = key_cls.to_ascii_lowercase();
        let (app_name, icon_key) = lookup
            .get(&lower)
            .or_else(|| lower.rsplit('.').next().and_then(|t| lookup.get(t)))
            .cloned()
            .unwrap_or_else(|| (key_cls.clone(), String::new()));
        let icon_name = icon_key.strip_prefix("xdg:").unwrap_or("").to_owned();

        let thumb_jpeg = if can_grim && idx < MAX_THUMB_COUNT {
            toplevels
                .iter()
                .find(|t| {
                    !used_ids.contains_key(&t.identifier)
                        && (t.app_id.eq_ignore_ascii_case(&c.class)
                            || t.app_id.eq_ignore_ascii_case(&c.initial_class))
                        && (t.title == c.title || c.title.is_empty())
                })
                .and_then(|t| {
                    used_ids.insert(t.identifier.clone(), true);
                    let mut cmd = Command::new("grim");
                    cmd.args([
                        "-T",
                        &t.identifier,
                        "-t",
                        "jpeg",
                        "-q",
                        "70",
                        "-s",
                        "0.25",
                        "-",
                    ]);
                    run_command_bounded(&mut cmd, THUMB_TIMEOUT, MAX_THUMB_BYTES).ok()
                })
        } else {
            None
        };

        cards.push(SwitcherCard {
            address: c.address,
            app_name,
            icon_name,
            title: c.title,
            width: c.width,
            height: c.height,
            display_index: c.monitor + 1,
            is_frontmost: idx == 0,
            thumb_jpeg,
        });
    }
    cards
}

pub struct VisualSwitcherWindow {
    window: Window,
    count_label: Label,
    grid: FlowBox,
    all_cards: RefCell<Vec<SwitcherCard>>,
    filtered: RefCell<Vec<usize>>,
    selected: Cell<usize>,
}

impl VisualSwitcherWindow {
    pub fn open(app: &Application) -> Rc<Self> {
        let window = build_tool_window(app, "Visual Window Switcher", PANEL_MAX_W, 460);
        let shell = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(SECTION_GAP)
            .width_request(PANEL_MIN_W)
            .css_classes(["flash-tool-shell"])
            .build();
        shell.set_margin_top(PANEL_PAD);
        shell.set_margin_bottom(PANEL_PAD);
        shell.set_margin_start(PANEL_PAD);
        shell.set_margin_end(PANEL_PAD);

        let top = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let search = Entry::builder()
            .placeholder_text("Filter windows…")
            .hexpand(true)
            .css_classes(["flash-tool-input"])
            .build();
        let count_label = Label::builder()
            .label("Loading…")
            .width_request(72)
            .xalign(1.0)
            .css_classes(["flash-tool-mono"])
            .build();
        let close_btn = Button::builder()
            .label("\u{2715}")
            .css_classes(["flash-tool-btn", "icon"])
            .build();
        top.append(&search);
        top.append(&count_label);
        top.append(&close_btn);
        shell.append(&top);

        let grid = FlowBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .column_spacing(CARD_GAP)
            .row_spacing(CARD_GAP)
            .max_children_per_line(MAX_COLS as u32)
            .min_children_per_line(1)
            .homogeneous(true)
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .max_content_height(430)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .child(&grid)
            .build();
        shell.append(&scroll);

        shell.append(
            &Label::builder()
                .label("Arrows / Tab to navigate · 1–9 quick jump · Enter to focus · Esc to close")
                .xalign(0.0)
                .css_classes(["flash-tool-muted"])
                .build(),
        );
        window.set_child(Some(&shell));

        let st = Rc::new(Self {
            window: window.clone(),
            count_label,
            grid,
            all_cards: RefCell::new(Vec::new()),
            filtered: RefCell::new(Vec::new()),
            selected: Cell::new(0),
        });

        search.connect_changed(|e| {
            let txt = e.text().to_string();
            with_app_state(move |app_st| {
                if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                    w.apply_filter(&txt);
                }
            });
        });

        close_btn.connect_clicked(|_| {
            with_app_state(|app_st| app_st.tools.close_visual_switcher());
        });

        let key = EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key.connect_key_pressed(|_, keyval, _, mods| {
            let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
            let handled = match keyval {
                gdk::Key::Escape => {
                    with_app_state(|app_st| app_st.tools.close_visual_switcher());
                    true
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.activate_selected();
                        }
                    });
                    true
                }
                gdk::Key::Tab if !shift => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.move_sel(1);
                        }
                    });
                    true
                }
                gdk::Key::ISO_Left_Tab | gdk::Key::Tab if shift => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.move_sel(-1);
                        }
                    });
                    true
                }
                gdk::Key::Right => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.move_sel(1);
                        }
                    });
                    true
                }
                gdk::Key::Left => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.move_sel(-1);
                        }
                    });
                    true
                }
                gdk::Key::Down => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.move_sel(MAX_COLS as isize);
                        }
                    });
                    true
                }
                gdk::Key::Up => {
                    with_app_state(|app_st| {
                        if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                            w.move_sel(-(MAX_COLS as isize));
                        }
                    });
                    true
                }
                k if mods.is_empty() => {
                    if let Some(ch) = k.to_unicode()
                        && let Some(d) = ch.to_digit(10)
                        && (1..=9).contains(&d)
                    {
                        with_app_state(move |app_st| {
                            if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                                w.activate_index((d - 1) as usize);
                            }
                        });
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if handled {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);

        window.connect_close_request(|_| {
            with_app_state(|app_st| {
                app_st.tools.visual_switcher = None;
            });
            glib::Propagation::Proceed
        });

        window.present();
        search.grab_focus();

        spawn_worker("flash-switcher-scan", || {
            let cards = collect_cards_with_thumbs();
            glib::MainContext::default().invoke(move || {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                        *w.all_cards.borrow_mut() = cards;
                        w.apply_filter("");
                    }
                });
            });
        });

        st
    }

    fn apply_filter(&self, query: &str) {
        let all = self.all_cards.borrow();
        let next = filter_cards(&all, query);
        // Classic Alt-Tab ergonomics: default to slot 2 (previous window) when query is empty.
        let default_sel = if query.trim().is_empty() && next.len() >= 2 {
            1
        } else {
            0
        };
        drop(all);
        *self.filtered.borrow_mut() = next;
        self.selected.set(default_sel);
        self.render();
    }

    fn move_sel(&self, delta: isize) {
        let len = self.filtered.borrow().len();
        if len == 0 {
            return;
        }
        let cur = self.selected.get() as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.selected.set(next);
        self.render();
    }

    fn activate_selected(&self) {
        self.activate_index(self.selected.get());
    }

    fn activate_index(&self, pos: usize) {
        let addr = {
            let filt = self.filtered.borrow();
            let all = self.all_cards.borrow();
            filt.get(pos)
                .and_then(|&idx| all.get(idx))
                .map(|c| c.address.clone())
        };
        let Some(address) = addr else {
            return;
        };
        self.close();
        spawn_worker("flash-switcher-focus", move || {
            let _ = hypr_windows::focus_window(&address);
        });
    }

    fn render(&self) {
        while let Some(c) = self.grid.first_child() {
            self.grid.remove(&c);
        }
        let all = self.all_cards.borrow();
        let filt = self.filtered.borrow();
        let noun = if filt.len() == 1 { "window" } else { "windows" };
        self.count_label.set_text(&format!("{} {noun}", filt.len()));
        let sel = self.selected.get();

        for (pos, &idx) in filt.iter().enumerate() {
            let card_data = &all[idx];
            let card = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(6)
                .width_request(CARD_W)
                .height_request(CARD_H)
                .css_classes(if pos == sel {
                    vec!["flash-tool-switcher-card", "selected"]
                } else {
                    vec!["flash-tool-switcher-card"]
                })
                .build();

            let preview_area = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .halign(Align::Center)
                .valign(Align::Center)
                .vexpand(true)
                .build();
            if let Some(bytes) = card_data.thumb_jpeg.as_ref()
                && let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from(bytes))
            {
                let pic = Picture::for_paintable(&tex);
                pic.set_can_shrink(true);
                pic.set_content_fit(gtk4::ContentFit::Contain);
                pic.set_height_request(64);
                preview_area.append(&pic);
            } else {
                let icon = if !card_data.icon_name.is_empty() {
                    Image::from_icon_name(&card_data.icon_name)
                } else {
                    Image::from_icon_name("application-x-executable")
                };
                icon.set_pixel_size(ICON_SIZE);
                preview_area.append(&icon);
            }
            card.append(&preview_area);

            let title_row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(6)
                .valign(Align::Center)
                .build();
            if pos < 9 {
                title_row.append(
                    &Label::builder()
                        .label(format!("{}", pos + 1))
                        .css_classes(["flash-tool-badge"])
                        .build(),
                );
            }
            title_row.append(
                &Label::builder()
                    .label(card_data.effective_title())
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-tool-title"])
                    .build(),
            );
            if card_data.is_frontmost {
                title_row.append(
                    &Label::builder()
                        .label("Active")
                        .css_classes(["flash-tool-badge", "accent"])
                        .build(),
                );
            }
            card.append(&title_row);

            let meta_row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(6)
                .build();
            meta_row.append(
                &Label::builder()
                    .label(format!(
                        "{} · {}×{}",
                        card_data.app_name, card_data.width, card_data.height
                    ))
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-tool-muted"])
                    .build(),
            );
            meta_row.append(
                &Label::builder()
                    .label(format!("Display {}", card_data.display_index))
                    .css_classes(["flash-tool-badge"])
                    .build(),
            );
            card.append(&meta_row);

            let btn = Button::builder()
                .child(&card)
                .css_classes(["flash-tool-btn"])
                .build();
            btn.connect_clicked(move |_| {
                with_app_state(move |app_st| {
                    if let Some(w) = app_st.tools.visual_switcher.as_ref() {
                        w.activate_index(pos);
                    }
                });
            });
            self.grid.insert(&btn, -1);
        }
    }

    pub fn close(&self) {
        self.window.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_turkish_diacritics_for_window_search() {
        assert_eq!(normalize_search("Çağrı İstanbul"), "cagri istanbul");
        assert_eq!(normalize_search("IŞIK"), "isik");
    }
}
