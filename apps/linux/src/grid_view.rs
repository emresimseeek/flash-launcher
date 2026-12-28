//! General reusable grid renderer used by `Scope::Emoji` (matching `EmojiGridView.swift`) and
//! ready for plugin/store grids.

use std::cell::RefCell;
use std::rc::Rc;

use flash_core::abi::Pick;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, EventControllerMotion, FlowBox, GestureClick, Label, Orientation,
    PolicyType, ScrolledWindow, SelectionMode,
};

use crate::block::ResultRow;
use crate::tokens;

/// `EmojiGridMetrics.tileHeight` (56 pt).
const TILE_HEIGHT: i32 = 56;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridCategoryPill {
    pub tag: String,
    pub title: String,
}

impl GridCategoryPill {
    pub fn emoji_pills() -> Vec<Self> {
        [
            ("", "All"),
            ("smileys", "Smileys"),
            ("people", "People"),
            ("nature", "Nature"),
            ("food", "Food"),
            ("travel", "Travel"),
            ("activities", "Activities"),
            ("objects", "Objects"),
            ("symbols", "Symbols"),
            ("flags", "Flags"),
        ]
        .into_iter()
        .map(|(tag, title)| Self {
            tag: tag.to_owned(),
            title: title.to_owned(),
        })
        .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridNavDirection {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridTileItem {
    pub index: usize,
    pub glyph: String,
    pub name: String,
    pub category: String,
}

impl GridTileItem {
    pub fn from_row(index: usize, row: &ResultRow) -> Self {
        Self {
            index,
            glyph: row.title.clone(),
            name: row.subtitle.clone(),
            category: row.accessory.clone(),
        }
    }
}

#[derive(Clone)]
pub struct GridCallbacks {
    pub on_select_category: Rc<dyn Fn(String)>,
    pub on_select_tile: Rc<dyn Fn(usize)>,
    pub on_activate_tile: Rc<dyn Fn(usize, Pick)>,
}

/// Reusable multi-column tile grid with optional category pill bar and bottom inspector bar.
pub struct GridView {
    pub root: GtkBox,
    pill_scroll: ScrolledWindow,
    pill_bar: GtkBox,
    scroll: ScrolledWindow,
    flow: FlowBox,
    empty_label: Label,
    inspector: GtkBox,
    inspector_badge: Label,
    inspector_name: Label,
    inspector_code: Label,
    inspector_cat: Label,
    pills: Vec<(String, Button)>,
    tiles: Vec<(usize, GtkBox)>,
    items: Rc<RefCell<Vec<GridTileItem>>>,
    pub selected_index: usize,
    hovered_index: Rc<RefCell<Option<usize>>>,
    pub selected_category: String,
    pub columns: usize,
    callbacks: GridCallbacks,
}

impl GridView {
    pub fn new(callbacks: GridCallbacks) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-grid-root"])
            .build();

        let pill_bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(tokens::space::XS as i32)
            .valign(Align::Center)
            .css_classes(["flash-grid-pills"])
            .build();
        let pill_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Automatic)
            .vscrollbar_policy(PolicyType::Never)
            .overlay_scrolling(true)
            .height_request(tokens::emoji::PILL_BAR_HEIGHT as i32)
            .child(&pill_bar)
            .build();
        let top_div = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-grid-divider"])
            .build();

        let flow = FlowBox::builder()
            .orientation(Orientation::Horizontal)
            .selection_mode(SelectionMode::None)
            .homogeneous(true)
            .column_spacing(tokens::emoji::GRID_SPACING as u32)
            .row_spacing(tokens::emoji::GRID_SPACING as u32)
            .min_children_per_line(tokens::emoji::COLUMNS as u32)
            .max_children_per_line(tokens::emoji::COLUMNS as u32)
            .valign(Align::Start)
            .css_classes(["flash-grid-scroll-content"])
            .build();

        let empty_label = Label::builder()
            .label("No items found")
            .halign(Align::Center)
            .valign(Align::Center)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-status-message"])
            .build();

        let content_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .build();
        content_box.append(&flow);
        content_box.append(&empty_label);

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .hexpand(true)
            .child(&content_box)
            .build();

        let bot_div = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-grid-divider"])
            .build();

        let inspector = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(tokens::space::S as i32)
            .valign(Align::Center)
            .css_classes(["flash-emoji-preview"])
            .build();
        let inspector_badge = Label::builder()
            .label("")
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-emoji-preview-badge"])
            .build();
        let inspector_name = Label::builder()
            .label("")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .valign(Align::Center)
            .css_classes(["flash-emoji-preview-name"])
            .build();
        let inspector_code = Label::builder()
            .label("")
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .valign(Align::Center)
            .hexpand(true)
            .css_classes(["flash-emoji-preview-code"])
            .build();
        let inspector_cat = Label::builder()
            .label("")
            .valign(Align::Center)
            .css_classes(["flash-emoji-preview-cat"])
            .build();
        let tab_hint = Label::builder()
            .label("\u{21E5} Category")
            .valign(Align::Center)
            .css_classes(["flash-emoji-preview-code"])
            .build();
        inspector.append(&inspector_badge);
        inspector.append(&inspector_name);
        inspector.append(&inspector_code);
        inspector.append(&inspector_cat);
        inspector.append(&tab_hint);

        root.append(&pill_scroll);
        root.append(&top_div);
        root.append(&scroll);
        root.append(&bot_div);
        root.append(&inspector);

        Self {
            root,
            pill_scroll,
            pill_bar,
            scroll,
            flow,
            empty_label,
            inspector,
            inspector_badge,
            inspector_name,
            inspector_code,
            inspector_cat,
            pills: Vec::new(),
            tiles: Vec::new(),
            items: Rc::new(RefCell::new(Vec::new())),
            selected_index: 0,
            hovered_index: Rc::new(RefCell::new(None)),
            selected_category: String::new(),
            columns: tokens::emoji::COLUMNS as usize,
            callbacks,
        }
    }

    pub fn set_pills(&mut self, pills: Vec<GridCategoryPill>) {
        while let Some(child) = self.pill_bar.first_child() {
            self.pill_bar.remove(&child);
        }
        self.pills.clear();
        let has_pills = !pills.is_empty();
        self.pill_scroll.set_visible(has_pills);
        for pill in pills {
            let btn = Button::builder()
                .label(&pill.title)
                .can_focus(false)
                .valign(Align::Center)
                .css_classes(if pill.tag == self.selected_category {
                    vec!["flash-grid-pill", "active"]
                } else {
                    vec!["flash-grid-pill"]
                })
                .build();
            let tag = pill.tag.clone();
            let cb = self.callbacks.on_select_category.clone();
            btn.connect_clicked(move |_| {
                let tag = tag.clone();
                let cb = cb.clone();
                glib::idle_add_local_once(move || cb(tag));
            });
            self.pill_bar.append(&btn);
            self.pills.push((pill.tag, btn));
        }
    }

    #[expect(dead_code, reason = "ready for window size presets and plugin grids")]
    pub fn set_columns(&mut self, columns: usize) {
        let cols = columns.max(1);
        self.columns = cols;
        self.flow.set_min_children_per_line(cols as u32);
        self.flow.set_max_children_per_line(cols as u32);
    }

    pub fn update_items(&mut self, items: Vec<GridTileItem>, selected: usize, category: &str) {
        self.selected_category = category.to_owned();
        for (tag, btn) in &self.pills {
            if tag == category {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }
        while let Some(child) = self.flow.first_child() {
            self.flow.remove(&child);
        }
        self.tiles.clear();
        *self.hovered_index.borrow_mut() = None;

        if items.is_empty() {
            self.flow.set_visible(false);
            self.empty_label.set_visible(true);
            self.inspector.set_visible(false);
            *self.items.borrow_mut() = items;
            self.selected_index = 0;
            return;
        }
        self.empty_label.set_visible(false);
        self.flow.set_visible(true);
        self.inspector.set_visible(true);
        self.selected_index = selected.min(items.len() - 1);

        for item in &items {
            let idx = item.index;
            let tile = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .halign(Align::Fill)
                .valign(Align::Center)
                .height_request(TILE_HEIGHT)
                .width_request(tokens::emoji::CELL_SIZE as i32)
                .css_classes(if idx == self.selected_index {
                    vec!["flash-emoji-tile", "selected"]
                } else {
                    vec!["flash-emoji-tile"]
                })
                .build();
            let glyph = Label::builder()
                .label(&item.glyph)
                .halign(Align::Center)
                .valign(Align::Center)
                .vexpand(true)
                .css_classes(["flash-emoji-glyph"])
                .build();
            tile.append(&glyph);
            tile.set_tooltip_text(Some(&item.name));

            let click = GestureClick::new();
            let cb_sel = self.callbacks.on_select_tile.clone();
            let cb_act = self.callbacks.on_activate_tile.clone();
            click.connect_pressed(move |_, n_press, _, _| {
                let cb_sel = cb_sel.clone();
                let cb_act = cb_act.clone();
                glib::idle_add_local_once(move || {
                    if n_press >= 2 {
                        cb_act(idx, Pick::Primary);
                    } else {
                        cb_sel(idx);
                    }
                });
            });
            tile.add_controller(click);

            let motion = EventControllerMotion::new();
            let hovered_ref = self.hovered_index.clone();
            let tile_ref = tile.clone();
            motion.connect_enter(move |_, _, _| {
                if let Ok(mut h) = hovered_ref.try_borrow_mut() {
                    *h = Some(idx);
                }
                if !tile_ref.has_css_class("selected") {
                    tile_ref.add_css_class("hovered");
                }
            });
            let hovered_ref2 = self.hovered_index.clone();
            let tile_ref2 = tile.clone();
            motion.connect_leave(move |_| {
                if let Ok(mut h) = hovered_ref2.try_borrow_mut()
                    && *h == Some(idx)
                {
                    *h = None;
                }
                tile_ref2.remove_css_class("hovered");
            });
            tile.add_controller(motion);

            self.flow.insert(&tile, -1);
            self.tiles.push((idx, tile));
        }
        *self.items.borrow_mut() = items;
        self.sync_inspector();
    }

    pub fn set_selected(&mut self, idx: usize) {
        let count = self.items.borrow().len();
        if count == 0 {
            return;
        }
        self.selected_index = idx.min(count - 1);
        for (i, tile) in &self.tiles {
            if *i == self.selected_index {
                tile.add_css_class("selected");
                tile.remove_css_class("hovered");
            } else {
                tile.remove_css_class("selected");
            }
        }
        self.sync_inspector();
        self.scroll_selected_into_view();
    }

    pub fn move_selection(&mut self, direction: GridNavDirection) -> usize {
        let count = self.items.borrow().len();
        let next = next_selection(self.selected_index, direction, count, self.columns);
        self.set_selected(next);
        next
    }

    pub fn cycle_category(&self, delta: isize) -> Option<String> {
        if self.pills.len() <= 1 {
            return None;
        }
        let cur = self
            .pills
            .iter()
            .position(|(tag, _)| tag == &self.selected_category)
            .unwrap_or(0) as isize;
        let len = self.pills.len() as isize;
        let next = ((cur + delta).rem_euclid(len)) as usize;
        self.pills.get(next).map(|(tag, _)| tag.clone())
    }

    #[expect(dead_code, reason = "ready for plugin grid callers")]
    pub fn item_count(&self) -> usize {
        self.items.borrow().len()
    }

    fn sync_inspector(&self) {
        let items = self.items.borrow();
        let item = self
            .hovered_index
            .try_borrow()
            .ok()
            .and_then(|h| h.and_then(|i| items.get(i)))
            .or_else(|| items.get(self.selected_index))
            .or_else(|| items.first());
        let Some(item) = item else {
            self.inspector.set_visible(false);
            return;
        };
        self.inspector_badge.set_label(&item.glyph);
        self.inspector_name.set_label(&item.name);
        let shortcode = format!(":{}:", item.name.to_lowercase().replace(' ', "_"));
        self.inspector_code.set_label(&shortcode);
        self.inspector_cat.set_label(&item.category);
        self.inspector_cat.set_visible(!item.category.is_empty());
        self.inspector.set_visible(true);
    }

    fn scroll_selected_into_view(&self) {
        let Some((_, tile)) = self.tiles.iter().find(|(i, _)| *i == self.selected_index) else {
            return;
        };
        let Some(bounds) = tile.compute_bounds(&self.flow) else {
            return;
        };
        let adj = self.scroll.vadjustment();
        let view_top = adj.value();
        let view_h = adj.page_size();
        if view_h <= 0.0 {
            return;
        }
        let top = f64::from(bounds.y());
        let bot = top + f64::from(bounds.height()) + tokens::emoji::GRID_SPACING;
        if top < view_top {
            adj.set_value(top);
        } else if bot > view_top + view_h {
            adj.set_value((bot - view_h).max(0.0));
        }
    }

    #[expect(dead_code, reason = "ready for plugin grid callers")]
    pub fn clear(&mut self) {
        while let Some(child) = self.flow.first_child() {
            self.flow.remove(&child);
        }
        self.tiles.clear();
        self.items.borrow_mut().clear();
        self.selected_index = 0;
        *self.hovered_index.borrow_mut() = None;
    }
}

/// Pure navigation helper matching `EmojiGridModel.nextSelection`.
pub fn next_selection(
    current: usize,
    direction: GridNavDirection,
    count: usize,
    columns: usize,
) -> usize {
    if count == 0 {
        return 0;
    }
    let cols = columns.max(1);
    let clamped = current.min(count - 1);
    match direction {
        GridNavDirection::Left => clamped.saturating_sub(1),
        GridNavDirection::Right => (clamped + 1).min(count - 1),
        GridNavDirection::Up => clamped.checked_sub(cols).unwrap_or(clamped),
        GridNavDirection::Down => {
            if clamped + cols < count {
                clamped + cols
            } else {
                let current_row = clamped / cols;
                let last_row = (count - 1) / cols;
                if current_row < last_row {
                    count - 1
                } else {
                    clamped
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_navigation_wraps_rows_and_clamps_bounds() {
        assert_eq!(next_selection(0, GridNavDirection::Left, 10, 4), 0);
        assert_eq!(next_selection(9, GridNavDirection::Right, 10, 4), 9);
        assert_eq!(next_selection(1, GridNavDirection::Down, 10, 4), 5);
        assert_eq!(next_selection(7, GridNavDirection::Down, 10, 4), 9);
        assert_eq!(next_selection(5, GridNavDirection::Up, 10, 4), 1);
        assert_eq!(next_selection(2, GridNavDirection::Up, 10, 4), 2);
    }
}
