//! Settings > Store page matching `StoreMarketplaceView.swift` and `StoreDetailDrawerView`.
//!
//! Browse, search, filter, inspect permissions, install, update, and remove plugins.
//! Local builds without a store root key or cloud origin show the macOS offline state cleanly.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::abi::{Pick, STORE_LINE_FLAG_NEW, Scope, StoreLineKind};
use flash_core::{Core, SearchRequest};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Image, Label, Orientation, Overlay, PolicyType, ScrolledWindow,
    Widget,
};

use crate::block::{ResultBlock, ResultRow};
use crate::icons::IconCache;
use crate::icons_palette;
use crate::plugins_ui::decoders::{StoreDetailInfo, decode_store_detail};
use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::theme;

/// `StitchStoreMetrics.drawerLeftFraction`.
const DRAWER_LIST_WIDTH: i32 = 250;
/// Search timeout waiting for the background core search block (bounded).
const SEARCH_WAIT_MS: u64 = 1500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StoreFilter {
    All,
    Installed,
    BuiltIn,
    Extensions,
}

type RerenderFn = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

impl StoreFilter {
    fn from_slug(raw: &str) -> Self {
        match raw {
            "installed" => Self::Installed,
            "builtin" => Self::BuiltIn,
            "extensions" => Self::Extensions,
            _ => Self::All,
        }
    }

    fn matches(self, row: &ResultRow) -> bool {
        let is_native = is_native_row(row);
        let is_installed = is_installed_row(row);
        match self {
            Self::All => true,
            Self::Installed => is_installed,
            Self::BuiltIn => is_native,
            Self::Extensions => !is_native,
        }
    }
}

fn is_native_row(row: &ResultRow) -> bool {
    row.icon_key.starts_with("storeicon:native.")
}

fn is_installed_row(row: &ResultRow) -> bool {
    matches!(
        row.accessory.as_str(),
        "Installed" | "Update" | "Turned off" | "Preparing\u{2026}" | "Downloading\u{2026}"
    )
}

struct StorePageState {
    query: String,
    filter: StoreFilter,
    selected_idx: Option<usize>,
    block: Option<ResultBlock>,
}

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let icon_cache = Rc::new(IconCache::new());
    let state = Rc::new(RefCell::new(StorePageState {
        query: String::new(),
        filter: StoreFilter::All,
        selected_idx: None,
        block: None,
    }));

    // Toolbar: search input + category segmented filter + Refresh button.
    let toolbar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .hexpand(true)
        .valign(Align::Center)
        .build();

    let status_lbl = kit::note_muted("");
    let body_holder = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .vexpand(true)
        .build();

    let rerender: RerenderFn = Rc::new(RefCell::new(None));
    let reload_store = {
        let ctx_c = ctx.clone();
        let st_c = state.clone();
        let status_c = status_lbl.clone();
        let rerender_c = rerender.clone();
        Rc::new(move || {
            let query = st_c.borrow().query.clone();
            let core = Arc::clone(&ctx_c.core);
            status_c.set_label("Loading Store\u{2026}");
            let (tx, rx) = std::sync::mpsc::channel::<Result<ResultBlock, String>>();
            crate::panel::spawn_worker("flash-store-search", move || {
                let res = run_store_search(&core, &query);
                let _ = tx.send(res);
            });
            let st_done = st_c.clone();
            let status_done = status_c.clone();
            let rerender_done = rerender_c.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
                match rx.try_recv() {
                    Ok(Ok(block)) => {
                        let mut st = st_done.borrow_mut();
                        if st.selected_idx.is_some_and(|i| i >= block.rows.len()) {
                            st.selected_idx = (!block.rows.is_empty()).then_some(0);
                        } else if st.selected_idx.is_none() && !block.rows.is_empty() {
                            st.selected_idx = Some(0);
                        }
                        let has_ext = block.rows.iter().any(|r| !is_native_row(r));
                        st.block = Some(block);
                        drop(st);
                        if !has_ext {
                            status_done.set_label(
                                "Plugin Store is currently offline. Built-in extensions are still available.",
                            );
                        } else {
                            status_done.set_label("");
                        }
                        if let Some(f) = rerender_done.borrow().as_ref() {
                            f();
                        }
                        glib::ControlFlow::Break
                    }
                    Ok(Err(err)) => {
                        status_done.set_label(&err);
                        if let Some(f) = rerender_done.borrow().as_ref() {
                            f();
                        }
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        status_done.set_label("Plugin Store is currently offline");
                        glib::ControlFlow::Break
                    }
                }
            });
        })
    };

    {
        let st_c = state.clone();
        let reload_c = reload_store.clone();
        let search = kit::search_field("Search extensions\u{2026}", "", move |text| {
            st_c.borrow_mut().query = text;
            reload_c();
        });
        toolbar.append(&search);
    }

    {
        let st_c = state.clone();
        let rerender_c = rerender.clone();
        let seg = kit::segmented_control(
            &[
                ("all", "All"),
                ("installed", "Installed"),
                ("builtin", "Built-in"),
                ("extensions", "Extensions"),
            ],
            "all",
            move |slug| {
                st_c.borrow_mut().filter = StoreFilter::from_slug(&slug);
                if let Some(f) = rerender_c.borrow().as_ref() {
                    f();
                }
            },
        );
        toolbar.append(&seg);
    }

    {
        let reload_c = reload_store.clone();
        toolbar.append(&kit::button("Refresh", move || reload_c()));
    }

    stack.append(&toolbar);
    stack.append(&status_lbl);
    stack.append(&body_holder);

    let render_fn: Rc<dyn Fn()> = {
        let ctx_c = ctx.clone();
        let st_c = state.clone();
        let icon_cache_c = icon_cache.clone();
        let body_c = body_holder.clone();
        let status_c = status_lbl.clone();
        let reload_c = reload_store.clone();
        let rerender_c = rerender.clone();
        Rc::new(move || {
            while let Some(c) = body_c.first_child() {
                body_c.remove(&c);
            }
            let (block, filter, selected_idx) = {
                let st = st_c.borrow();
                (st.block.clone(), st.filter, st.selected_idx)
            };
            let Some(block) = block else {
                body_c.append(&offline_empty_card(
                    "Plugin Store is currently offline",
                    "Check your internet connection or configure a store catalog in Settings.",
                ));
                return;
            };
            let visible: Vec<(usize, &ResultRow)> = block
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| filter.matches(r))
                .collect();

            if visible.is_empty() {
                let (title, sub) = if block.rows.is_empty() {
                    (
                        "Plugin Store is currently offline",
                        "Check your internet connection or configure a store catalog in Settings.",
                    )
                } else {
                    ("No matching plugins", "Try a different search or filter.")
                };
                body_c.append(&offline_empty_card(title, sub));
                return;
            }

            // Left list rail (`StitchStoreMetrics.drawerLeftFraction` ~ 250 px)
            let rail_card = kit::card();
            rail_card.set_width_request(DRAWER_LIST_WIDTH);
            rail_card.set_hexpand(false);
            let rail_list = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::SIDEBAR_ROW_GAP as i32)
                .margin_start(css::SIDEBAR_PAD_H as i32)
                .margin_end(css::SIDEBAR_PAD_H as i32)
                .margin_top(css::SIDEBAR_PAD_H as i32)
                .margin_bottom(css::SIDEBAR_PAD_H as i32)
                .build();

            for &(idx, row) in &visible {
                let is_sel = selected_idx == Some(idx);
                let btn = Button::builder()
                    .css_classes(if is_sel {
                        vec!["flash-sidebar-row", "selected"]
                    } else {
                        vec!["flash-sidebar-row"]
                    })
                    .build();
                let row_wrap = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(css::ROW_SPACING as i32)
                    .valign(Align::Center)
                    .build();
                let row_key = ctx_c
                    .core
                    .row_item_key(block.query_no, block.block_no, idx as u32)
                    .unwrap_or_default();
                row_wrap.append(&store_icon_widget(&icon_cache_c, row, &row_key, 26));
                let col = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .spacing(1)
                    .hexpand(true)
                    .build();
                let top = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(css::ROW_SPACING as i32)
                    .build();
                top.append(
                    &Label::builder()
                        .label(&row.title)
                        .xalign(0.0)
                        .hexpand(true)
                        .ellipsize(gtk4::pango::EllipsizeMode::End)
                        .css_classes(["flash-settings-row-title"])
                        .build(),
                );
                let badge_txt = if !row.accessory.is_empty() {
                    row.accessory.as_str()
                } else {
                    "Install"
                };
                top.append(
                    &Label::builder()
                        .label(badge_txt)
                        .css_classes(["flash-settings-badge"])
                        .build(),
                );
                col.append(&top);
                col.append(
                    &Label::builder()
                        .label(&row.subtitle)
                        .xalign(0.0)
                        .ellipsize(gtk4::pango::EllipsizeMode::End)
                        .css_classes(["flash-settings-row-desc"])
                        .build(),
                );
                row_wrap.append(&col);
                btn.set_child(Some(&row_wrap));
                let st_sel = st_c.clone();
                let rr = rerender_c.clone();
                btn.connect_clicked(move |_| {
                    st_sel.borrow_mut().selected_idx = Some(idx);
                    if let Some(f) = rr.borrow().as_ref() {
                        f();
                    }
                });
                rail_list.append(&btn);
            }

            let rail_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .vscrollbar_policy(PolicyType::Automatic)
                .overlay_scrolling(true)
                .vexpand(true)
                .child(&rail_list)
                .build();
            rail_card.append(&rail_scroll);
            body_c.append(&rail_card);

            // Right detail pane
            let active_idx = selected_idx
                .filter(|idx| visible.iter().any(|(i, _)| i == idx))
                .unwrap_or(visible[0].0);
            let Some(row) = block.rows.get(active_idx) else {
                return;
            };
            let item_key = ctx_c
                .core
                .row_item_key(block.query_no, block.block_no, active_idx as u32)
                .unwrap_or_default();
            let detail_lines = if !item_key.is_empty() {
                ctx_c
                    .core
                    .store_detail_list(&item_key)
                    .ok()
                    .map(|raw| decode_store_detail(&raw))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };

            let detail_card = kit::card();
            detail_card.set_hexpand(true);
            detail_card.set_vexpand(true);
            let detail_inner = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::ROW_SPACING as i32)
                .margin_start(css::CARD_PAD_H as i32)
                .margin_end(css::CARD_PAD_H as i32)
                .margin_top(css::CARD_PAD_V as i32)
                .margin_bottom(css::CARD_PAD_V as i32)
                .build();

            let head = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .valign(Align::Center)
                .build();
            head.append(&store_icon_widget(&icon_cache_c, row, &item_key, 36));
            let head_text = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::TINY_GAP as i32)
                .hexpand(true)
                .build();
            let title_line = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            title_line.append(
                &Label::builder()
                    .label(&row.title)
                    .xalign(0.0)
                    .css_classes(["flash-settings-module-title"])
                    .build(),
            );
            title_line.append(
                &Label::builder()
                    .label(if is_native_row(row) {
                        "Built-in"
                    } else {
                        "Extension"
                    })
                    .css_classes(["flash-settings-badge"])
                    .build(),
            );
            head_text.append(&title_line);
            if let Some(byline) = detail_lines
                .iter()
                .find(|l| l.kind == StoreLineKind::Byline)
            {
                head_text.append(
                    &Label::builder()
                        .label(&byline.text)
                        .xalign(0.0)
                        .css_classes(["flash-settings-row-desc"])
                        .build(),
                );
            }
            head.append(&head_text);
            detail_inner.append(&head);
            kit::add_divider(&detail_inner);

            for line in &detail_lines {
                render_detail_line(&detail_inner, line);
            }
            if detail_lines.is_empty() {
                detail_inner.append(&kit::note_muted(&row.subtitle));
            }

            let detail_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .vscrollbar_policy(PolicyType::Automatic)
                .overlay_scrolling(true)
                .vexpand(true)
                .child(&detail_inner)
                .build();
            detail_card.append(&detail_scroll);

            kit::add_divider(&detail_card);
            let actions_bar = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .margin_start(css::CARD_PAD_H as i32)
                .margin_end(css::CARD_PAD_H as i32)
                .margin_top(css::CARD_COMPACT_PAD_V as i32)
                .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
                .build();
            let is_installed = is_installed_row(row);
            let is_native = is_native_row(row);
            let primary_label = if row.accessory == "Removed by the store" {
                "Remove Plugin"
            } else if row.accessory == "Update" {
                "Update Plugin"
            } else if is_installed {
                if is_native {
                    "Open Settings"
                } else {
                    "Open Plugin"
                }
            } else if is_native {
                "Install"
            } else {
                "Install Plugin"
            };

            let act_activate = |pick: Pick, label: &'static str| {
                let core = Arc::clone(&ctx_c.core);
                let qno = block.query_no;
                let bno = block.block_no;
                let st_lbl = status_c.clone();
                let reload_after = reload_c.clone();
                move || match core.activate(qno, bno, active_idx as u32, pick) {
                    Ok(action) => {
                        let display = gtk4::gdk::Display::default();
                        let outcome = crate::actions::execute(action, display.as_ref());
                        crate::panel::with_app_state(move |st| {
                            st.apply_action_outcome(outcome, false);
                        });
                        st_lbl.set_label(label);
                        reload_after();
                    }
                    Err(e) => st_lbl.set_label(&format!("Action failed: {e}")),
                }
            };

            actions_bar.append(&kit::primary_button(
                primary_label,
                act_activate(Pick::Primary, "Updated."),
            ));
            if !is_native {
                actions_bar.append(&kit::button(
                    "View Source",
                    act_activate(Pick::Alternate, "Opening source\u{2026}"),
                ));
            }
            if is_installed {
                let rm_pick = if is_native {
                    Pick::Alternate
                } else {
                    Pick::Action3
                };
                actions_bar.append(&kit::danger_text_button(
                    "Uninstall",
                    act_activate(rm_pick, "Removed."),
                ));
            }
            detail_card.append(&actions_bar);
            body_c.append(&detail_card);
        })
    };
    *rerender.borrow_mut() = Some(render_fn);
    reload_store();

    stack.set_vexpand(true);
    let pad = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-settings-content"])
        .build();
    pad.append(&stack);
    pad.upcast()
}

fn offline_empty_card(title: &str, subtitle: &str) -> GtkBox {
    let card = kit::card();
    card.set_hexpand(true);
    card.set_vexpand(true);
    let inner = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::Center)
        .valign(Align::Center)
        .vexpand(true)
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_top(css::CARD_PAD_V as i32)
        .margin_bottom(css::CARD_PAD_V as i32)
        .build();
    inner.append(
        &Label::builder()
            .label(title)
            .css_classes(["flash-settings-module-title"])
            .build(),
    );
    inner.append(&kit::note_muted(subtitle));
    card.append(&inner);
    card
}

fn render_detail_line(target: &GtkBox, line: &StoreDetailInfo) {
    let p = theme::current_palette();
    match line.kind {
        StoreLineKind::Title | StoreLineKind::Byline => {}
        StoreLineKind::Paragraph => {
            target.append(
                &Label::builder()
                    .label(&line.text)
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["flash-settings-row-desc"])
                    .build(),
            );
        }
        StoreLineKind::Heading => {
            target.append(
                &Label::builder()
                    .label(line.text.to_uppercase())
                    .xalign(0.0)
                    .margin_top(css::ROW_SPACING as i32)
                    .css_classes(["flash-settings-section-title"])
                    .build(),
            );
        }
        StoreLineKind::Item => {
            let lbl = Label::builder()
                .label(&line.text)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["flash-settings-badge"])
                .build();
            if line.flags & STORE_LINE_FLAG_NEW != 0 {
                let _ = p.status_success;
                lbl.add_css_class("positive");
            }
            target.append(&lbl);
        }
        StoreLineKind::ItemNone | StoreLineKind::Note => {
            target.append(&kit::note_muted(&line.text));
        }
        StoreLineKind::Warning => {
            target.append(&kit::note_error(&line.text));
        }
        StoreLineKind::Code => {
            target.append(
                &Label::builder()
                    .label(&line.text)
                    .xalign(0.0)
                    .wrap(true)
                    .selectable(true)
                    .css_classes(["flash-page-code"])
                    .build(),
            );
        }
    }
}

/// Runs a one-shot `Scope::Store` search by waiting briefly on the core's event stream.
/// Because `PanelApp` owns the live `EventSink`, we query directly against a bounded wait when
/// Store scope rows are delivered to `PanelApp`.
fn run_store_search(core: &Core, query: &str) -> Result<ResultBlock, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let req = SearchRequest {
        text: query,
        scope: Scope::Store,
        limit: 100,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let qno = core
        .search(&req)
        .map_err(|e| format!("Store search failed: {e}"))?;
    STORE_WAITERS.with(|_| {});
    let waiter = STORE_WAITER.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut slot) = waiter.lock() {
        *slot = Some((qno, tx));
    }
    let bytes = rx
        .recv_timeout(std::time::Duration::from_millis(SEARCH_WAIT_MS))
        .map_err(|_| "Plugin Store is currently offline".to_owned())?;
    ResultBlock::decode_slice(&bytes).ok_or_else(|| "Could not decode store results.".to_owned())
}

type StoreWaiter = (u64, std::sync::mpsc::Sender<Vec<u8>>);
static STORE_WAITER: std::sync::OnceLock<std::sync::Mutex<Option<StoreWaiter>>> =
    std::sync::OnceLock::new();

thread_local! {
    static STORE_WAITERS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Delivers a `Scope::Store` result block to the Settings Store page if one is waiting.
pub fn try_deliver_store_results(bytes: &[u8]) -> bool {
    let Some(waiter) = STORE_WAITER.get() else {
        return false;
    };
    let Ok(mut slot) = waiter.lock() else {
        return false;
    };
    let Some((qno, _)) = slot.as_ref() else {
        return false;
    };
    let Some(block_qno) = bytes
        .get(8..16)
        .and_then(|s| s.try_into().ok())
        .map(u64::from_le_bytes)
    else {
        return false;
    };
    if *qno != block_qno {
        return false;
    }
    if let Some((_, tx)) = slot.take() {
        let _ = tx.send(bytes.to_vec());
        return true;
    }
    false
}

fn store_icon_widget(icons: &IconCache, row: &ResultRow, item_key: &str, px: i32) -> Widget {
    if row.icon_key.starts_with("storeicon:path:")
        && let Some(tex) = icons.store_path_texture(&row.icon_key)
    {
        return Image::builder()
            .paintable(&tex)
            .pixel_size(px)
            .width_request(px)
            .height_request(px)
            .valign(Align::Center)
            .build()
            .upcast();
    }
    let is_notice = row.icon_key == "storeicon:warning" || row.icon_key == "storeicon:finding";
    let (tone, lucide) =
        icons_palette::store_item_icon(&row.icon_key, item_key, &row.title, is_notice);
    let overlay = Overlay::builder()
        .width_request(px)
        .height_request(px)
        .valign(Align::Center)
        .build();
    if let Some(bg) = icons.tone_tile_texture(tone, px) {
        overlay.set_child(Some(
            &Image::builder().paintable(&bg).pixel_size(px).build(),
        ));
    }
    let sym_px = (f64::from(px) * 0.52).round() as i32;
    if let Some(fg) = icons.lucide_white_texture(lucide, sym_px) {
        overlay.add_overlay(
            &Image::builder()
                .paintable(&fg)
                .pixel_size(sym_px)
                .halign(Align::Center)
                .valign(Align::Center)
                .build(),
        );
    }
    overlay.upcast()
}
