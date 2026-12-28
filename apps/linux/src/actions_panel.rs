//! Floating actions popover (Super+K / Ctrl+K) and Open With sub-list, matching
//! `apps/mac/Flash/Sources/FlashKit/Launcher/ActionPanel.swift`.

use flash_core::plugins::clipboard::ClipRecentWindow;
use flash_core::row_actions::{
    ROW_ACTION_FLAG_DESTRUCTIVE, ROW_ACTION_FLAG_TERTIARY, RowAction, RowActionKind,
};
use gtk4::gdk;
use gtk4::gio;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Entry, EventControllerMotion, GestureClick, Image, Label, Orientation,
    PolicyType, ScrolledWindow,
};

use crate::icons::IconCache;
use crate::panel::APP_STATE;
use crate::rows::make_keycap;
use crate::shortcuts;
use crate::theme;
use crate::tokens;

/// `ActionPanel.swift`: `static let placeholder = "Search for actions\u{2026}"`.
const FILTER_PLACEHOLDER: &str = "Search for actions\u{2026}";
/// `ThemeMetrics.swift`: `PanelChromeMetrics.actionsIconSize` (15 pt).
const ICON_SIZE: i32 = 15;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.actionsFilterIconSize` (13 pt).
const FILTER_ICON_SIZE: i32 = 13;

/// One application entry in the Open With sub-list.
#[derive(Debug, Clone)]
pub struct OpenWithApp {
    pub name: String,
    pub is_default: bool,
    pub app_info: gio::AppInfo,
}

/// Widgets and runtime state for the floating actions popover.
pub struct ActionPanel {
    /// Click-catching scrim placed behind the popover while open so outside clicks close only it.
    pub scrim: GtkBox,
    /// The elevated popover container.
    pub container: GtkBox,
    header_title: Label,
    header_kind: Label,
    pub scroll: ScrolledWindow,
    pub list_box: GtkBox,
    pub filter_entry: Entry,
    pub is_open: bool,
    pub is_showing_open_with: bool,
    pub is_showing_paste_as: bool,
    pub is_showing_delete_recent: bool,
    pub open_with_path: Option<String>,
    all_actions: Vec<RowAction>,
    pub shown_actions: Vec<RowAction>,
    all_paste_as: Vec<RowAction>,
    all_windows: Vec<ClipRecentWindow>,
    pub shown_windows: Vec<ClipRecentWindow>,
    all_apps: Vec<OpenWithApp>,
    pub shown_apps: Vec<OpenWithApp>,
    pub selection: usize,
    hovered: Option<usize>,
    row_widgets: Vec<(usize, GtkBox, bool)>,
    pub suppress_filter: bool,
}

impl ActionPanel {
    pub fn new(icons: &IconCache) -> Self {
        let scrim = GtkBox::builder()
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-actions-scrim"])
            .build();

        let scrim_click = GestureClick::new();
        scrim_click.connect_pressed(|gesture, _, _, _| {
            gesture.set_state(gtk4::EventSequenceState::Claimed);
            crate::panel::with_app_state(|st| st.close_actions());
        });
        scrim.add_controller(scrim_click);

        let offset = tokens::actions::OFFSET as i32;
        let bottom_offset =
            (theme::CAPSULE_HEIGHT + theme::CAPSULE_INSET_BOTTOM + tokens::actions::OFFSET) as i32;
        let container = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(tokens::actions::WIDTH as i32)
            .halign(Align::End)
            .valign(Align::End)
            .margin_end(offset)
            .margin_bottom(bottom_offset)
            .margin_top(offset)
            .overflow(gtk4::Overflow::Hidden)
            .visible(false)
            .css_classes(["flash-actions-panel"])
            .build();

        // Absorb clicks inside the popover so the scrim does not dismiss it.
        let panel_click = GestureClick::new();
        panel_click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
        panel_click.connect_pressed(|gesture, _, _, _| {
            gesture.set_state(gtk4::EventSequenceState::Claimed);
        });
        container.add_controller(panel_click);

        // Header: selected row's title left, kind badge right.
        let header_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .height_request(
                (tokens::launcher::SECTION_HEADER_HEIGHT + tokens::launcher::ROW_INSET) as i32,
            )
            .css_classes(["flash-actions-header"])
            .build();

        let header_title = Label::builder()
            .label("")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .valign(Align::Center)
            .css_classes(["flash-actions-title"])
            .build();
        let header_kind = Label::builder()
            .label("")
            .xalign(1.0)
            .valign(Align::Center)
            .css_classes(["flash-actions-kind"])
            .build();
        header_box.append(&header_title);
        header_box.append(&header_kind);
        container.append(&header_box);

        // Scrollable action items list.
        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .css_classes(["flash-actions-list"])
            .build();
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .propagate_natural_height(true)
            .max_content_height(
                (tokens::actions::MAX_VISIBLE_ITEMS * tokens::actions::ITEM_HEIGHT
                    + tokens::space::XS * 2.0) as i32,
            )
            .css_classes(["flash-list-scroll"])
            .child(&list_box)
            .build();
        container.append(&scroll);

        // Bottom divider + filter field strip.
        let divider = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-actions-divider"])
            .build();
        container.append(&divider);

        let filter_strip = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .height_request(tokens::actions::FILTER_HEIGHT as i32)
            .css_classes(["flash-actions-filter-strip"])
            .build();
        let filter_icon = Image::builder()
            .width_request(FILTER_ICON_SIZE)
            .height_request(FILTER_ICON_SIZE)
            .pixel_size(FILTER_ICON_SIZE)
            .valign(Align::Center)
            .css_classes(["flash-actions-filter-icon"])
            .build();
        if let Some(tex) = icons.lucide_texture("search", FILTER_ICON_SIZE) {
            filter_icon.set_paintable(Some(&tex));
        } else {
            filter_icon.set_icon_name(Some("system-search-symbolic"));
        }
        let filter_entry = Entry::builder()
            .hexpand(true)
            .valign(Align::Center)
            .has_frame(false)
            .placeholder_text(FILTER_PLACEHOLDER)
            .css_classes(["flash-actions-filter"])
            .build();
        filter_entry.connect_overwrite_mode_notify(|e| {
            if e.is_overwrite_mode() {
                e.set_overwrite_mode(false);
            }
        });
        filter_strip.append(&filter_icon);
        filter_strip.append(&filter_entry);
        container.append(&filter_strip);

        filter_entry.connect_changed(|e| {
            let text = e.text().to_string();
            APP_STATE.with(|slot| {
                if let Some(rc) = slot.borrow().clone() {
                    // Re-entrant text changes occur when resetting filter on open/close.
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return;
                    };
                    if st.actions_panel.suppress_filter {
                        return;
                    }
                    st.actions_panel.apply_filter(&text);
                }
            });
        });

        Self {
            scrim,
            container,
            header_title,
            header_kind,
            scroll,
            list_box,
            filter_entry,
            is_open: false,
            is_showing_open_with: false,
            is_showing_paste_as: false,
            is_showing_delete_recent: false,
            open_with_path: None,
            all_actions: Vec::new(),
            shown_actions: Vec::new(),
            all_paste_as: Vec::new(),
            all_windows: Vec::new(),
            shown_windows: Vec::new(),
            all_apps: Vec::new(),
            shown_apps: Vec::new(),
            selection: 0,
            hovered: None,
            row_widgets: Vec::new(),
            suppress_filter: false,
        }
    }

    pub fn is_in_sublist(&self) -> bool {
        self.is_showing_open_with || self.is_showing_paste_as || self.is_showing_delete_recent
    }

    pub fn show(&mut self, actions: Vec<RowAction>, title: &str, kind: &str) {
        self.is_open = true;
        self.is_showing_open_with = false;
        self.is_showing_paste_as = false;
        self.is_showing_delete_recent = false;
        self.open_with_path = None;
        self.all_apps.clear();
        self.shown_apps.clear();
        self.all_paste_as.clear();
        self.all_windows.clear();
        self.shown_windows.clear();
        self.header_title.set_label(title);
        self.header_kind.set_label(kind);
        self.header_kind.set_visible(!kind.is_empty());
        self.all_actions = actions;
        self.set_filter_text("");
        self.apply_filter("");
        self.scrim.set_visible(true);
        self.container.set_visible(true);
        self.filter_entry.grab_focus();
    }

    pub fn show_open_with(&mut self, path: String, apps: Vec<OpenWithApp>) {
        self.is_showing_open_with = true;
        self.is_showing_paste_as = false;
        self.is_showing_delete_recent = false;
        self.open_with_path = Some(path);
        self.all_apps = apps;
        self.header_title.set_label("Open With");
        self.header_kind.set_visible(false);
        self.set_filter_text("");
        self.apply_filter("");
        self.scrim.set_visible(true);
        self.container.set_visible(true);
        self.filter_entry.grab_focus();
    }

    pub fn show_paste_as(&mut self, items: Vec<RowAction>) {
        self.is_showing_open_with = false;
        self.is_showing_paste_as = true;
        self.is_showing_delete_recent = false;
        self.all_paste_as = items;
        self.header_title.set_label("Paste As");
        self.header_kind.set_visible(false);
        self.set_filter_text("");
        self.apply_filter("");
        self.scrim.set_visible(true);
        self.container.set_visible(true);
        self.filter_entry.grab_focus();
    }

    pub fn show_delete_recent(&mut self, windows: Vec<ClipRecentWindow>) {
        self.is_showing_open_with = false;
        self.is_showing_paste_as = false;
        self.is_showing_delete_recent = true;
        self.all_windows = windows;
        self.header_title.set_label("Delete Recent Clips");
        self.header_kind.set_visible(false);
        self.set_filter_text("");
        self.apply_filter("");
        self.scrim.set_visible(true);
        self.container.set_visible(true);
        self.filter_entry.grab_focus();
    }

    pub fn return_to_actions(&mut self, title: &str, kind: &str) {
        self.is_showing_open_with = false;
        self.is_showing_paste_as = false;
        self.is_showing_delete_recent = false;
        self.open_with_path = None;
        self.all_apps.clear();
        self.shown_apps.clear();
        self.all_paste_as.clear();
        self.all_windows.clear();
        self.shown_windows.clear();
        self.header_title.set_label(title);
        self.header_kind.set_label(kind);
        self.header_kind.set_visible(!kind.is_empty());
        self.set_filter_text("");
        self.apply_filter("");
        self.filter_entry.grab_focus();
    }

    pub fn hide(&mut self) {
        self.is_open = false;
        self.is_showing_open_with = false;
        self.is_showing_paste_as = false;
        self.is_showing_delete_recent = false;
        self.open_with_path = None;
        self.hovered = None;
        self.scrim.set_visible(false);
        self.container.set_visible(false);
        self.clear_rows();
    }

    pub fn set_filter_text(&mut self, text: &str) {
        self.suppress_filter = true;
        self.filter_entry.set_text(text);
        self.filter_entry.set_position(-1);
        self.suppress_filter = false;
    }

    pub fn apply_filter(&mut self, query: &str) {
        let wanted = query.trim().to_lowercase();
        self.hovered = None;
        if self.is_showing_open_with {
            self.shown_apps = filter_open_with_apps(&self.all_apps, &wanted);
            self.selection = 0;
            self.rebuild_open_with_rows();
        } else if self.is_showing_paste_as {
            self.shown_actions = filter_actions(&self.all_paste_as, &wanted);
            self.selection = 0;
            self.rebuild_action_rows();
        } else if self.is_showing_delete_recent {
            self.shown_windows = self
                .all_windows
                .iter()
                .filter(|w| wanted.is_empty() || w.title.to_lowercase().contains(&wanted))
                .copied()
                .collect();
            self.selection = 0;
            self.rebuild_delete_recent_rows();
        } else {
            self.shown_actions = filter_actions(&self.all_actions, &wanted);
            self.selection = 0;
            self.rebuild_action_rows();
        }
        self.sync_styles();
    }

    pub fn move_selection(&mut self, delta: isize) {
        let count = if self.is_showing_open_with {
            self.shown_apps.len()
        } else if self.is_showing_delete_recent {
            self.shown_windows.len()
        } else {
            self.shown_actions.len()
        };
        if count == 0 {
            return;
        }
        let next = (self.selection as isize + delta).clamp(0, (count - 1) as isize) as usize;
        if next == self.selection {
            return;
        }
        self.selection = next;
        self.sync_styles();
        self.scroll_selected_into_view();
    }

    pub fn set_hovered(&mut self, idx: Option<usize>) {
        if self.hovered == idx {
            return;
        }
        self.hovered = idx;
        self.sync_styles();
    }

    pub fn selected_action(&self) -> Option<RowAction> {
        self.shown_actions.get(self.selection).cloned()
    }

    pub fn selected_open_with(&self) -> Option<(String, OpenWithApp)> {
        let path = self.open_with_path.clone()?;
        let app = self.shown_apps.get(self.selection)?.clone();
        Some((path, app))
    }

    pub fn selected_delete_recent(&self) -> Option<ClipRecentWindow> {
        self.shown_windows.get(self.selection).copied()
    }

    fn rebuild_delete_recent_rows(&mut self) {
        self.clear_rows();
        if self.shown_windows.is_empty() {
            let empty = Label::builder()
                .label("No matching windows")
                .xalign(0.5)
                .valign(Align::Center)
                .height_request(tokens::actions::ITEM_HEIGHT as i32)
                .css_classes(["flash-actions-empty"])
                .build();
            self.list_box.append(&empty);
            return;
        }
        for (idx, window) in self.shown_windows.iter().enumerate() {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .valign(Align::Center)
                .height_request(tokens::actions::ITEM_HEIGHT as i32)
                .css_classes(["flash-action-row", "destructive"])
                .build();
            let icon = Image::builder()
                .icon_name("user-trash-symbolic")
                .pixel_size(ICON_SIZE)
                .width_request(ICON_SIZE)
                .height_request(ICON_SIZE)
                .valign(Align::Center)
                .css_classes(["flash-action-icon"])
                .build();
            row.append(&icon);
            let title = Label::builder()
                .label(window.title)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .valign(Align::Center)
                .css_classes(["flash-action-title"])
                .build();
            row.append(&title);
            attach_action_row_controllers(&row, idx);
            self.list_box.append(&row);
            self.row_widgets.push((idx, row, true));
        }
    }

    fn clear_rows(&mut self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }
        self.row_widgets.clear();
    }

    fn rebuild_action_rows(&mut self) {
        self.clear_rows();
        if self.shown_actions.is_empty() {
            let empty = Label::builder()
                .label("No matching actions")
                .xalign(0.5)
                .valign(Align::Center)
                .height_request(tokens::actions::ITEM_HEIGHT as i32)
                .css_classes(["flash-actions-empty"])
                .build();
            self.list_box.append(&empty);
            return;
        }

        let mut last_section: Option<&str> = None;
        for idx in 0..self.shown_actions.len() {
            let action = &self.shown_actions[idx];
            let section = action
                .extra
                .as_ref()
                .map(|e| e.section.as_ref())
                .filter(|s| !s.is_empty());
            if let Some(sec) = section
                && last_section != Some(sec)
            {
                let header = Label::builder()
                    .label(sec)
                    .xalign(0.0)
                    .css_classes(["flash-actions-section"])
                    .build();
                self.list_box.append(&header);
                last_section = Some(sec);
            }

            let destructive = action.flags & ROW_ACTION_FLAG_DESTRUCTIVE != 0;
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .valign(Align::Center)
                .height_request(tokens::actions::ITEM_HEIGHT as i32)
                .css_classes(if destructive {
                    vec!["flash-action-row", "destructive"]
                } else {
                    vec!["flash-action-row"]
                })
                .build();

            let icon = Image::builder()
                .icon_name(action_icon_name(action.kind))
                .pixel_size(ICON_SIZE)
                .width_request(ICON_SIZE)
                .height_request(ICON_SIZE)
                .valign(Align::Center)
                .css_classes(["flash-action-icon"])
                .build();
            row.append(&icon);

            let title = Label::builder()
                .label(action.title.as_ref())
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .valign(Align::Center)
                .css_classes(["flash-action-title"])
                .build();
            row.append(&title);

            let caps = if let Some(sc) = &action.shortcut {
                shortcuts::render_keycaps(sc)
            } else if action.flags & ROW_ACTION_FLAG_TERTIARY != 0 {
                shortcuts::tertiary_keycaps()
            } else {
                Vec::new()
            };
            if !caps.is_empty() {
                let keys_box = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(tokens::space::XS as i32)
                    .valign(Align::Center)
                    .css_classes(["flash-action-keys"])
                    .build();
                for cap in caps {
                    keys_box.append(&make_keycap(&cap, false));
                }
                row.append(&keys_box);
            }

            attach_action_row_controllers(&row, idx);
            self.list_box.append(&row);
            self.row_widgets.push((idx, row, destructive));
        }
    }

    fn rebuild_open_with_rows(&mut self) {
        self.clear_rows();
        if self.shown_apps.is_empty() {
            let msg = if self.all_apps.is_empty() {
                "No app opens this item"
            } else {
                "No matching apps"
            };
            let empty = Label::builder()
                .label(msg)
                .xalign(0.5)
                .valign(Align::Center)
                .height_request(tokens::actions::ITEM_HEIGHT as i32)
                .css_classes(["flash-actions-empty"])
                .build();
            self.list_box.append(&empty);
            return;
        }

        let display = gdk::Display::default();
        for (idx, app) in self.shown_apps.iter().enumerate() {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .valign(Align::Center)
                .height_request(tokens::actions::ITEM_HEIGHT as i32)
                .css_classes(["flash-action-row"])
                .build();

            let icon = Image::builder()
                .pixel_size(ICON_SIZE)
                .width_request(ICON_SIZE)
                .height_request(ICON_SIZE)
                .valign(Align::Center)
                .css_classes(["flash-action-icon"])
                .build();
            if let Some(gicon) = app.app_info.icon() {
                icon.set_from_gicon(&gicon);
            } else if display.is_some() {
                icon.set_icon_name(Some("application-x-executable-symbolic"));
            }
            row.append(&icon);

            let title = Label::builder()
                .label(&app.name)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .valign(Align::Center)
                .css_classes(["flash-action-title"])
                .build();
            row.append(&title);

            if app.is_default {
                let badge = Label::builder()
                    .label("Default")
                    .xalign(1.0)
                    .valign(Align::Center)
                    .css_classes(["flash-actions-kind"])
                    .build();
                row.append(&badge);
            }

            attach_action_row_controllers(&row, idx);
            self.list_box.append(&row);
            self.row_widgets.push((idx, row, false));
        }
    }

    fn sync_styles(&self) {
        for (idx, row, _) in &self.row_widgets {
            let is_sel = *idx == self.selection;
            let is_hov = !is_sel && self.hovered == Some(*idx);
            if is_sel {
                row.add_css_class("selected");
                row.remove_css_class("hovered");
            } else if is_hov {
                row.remove_css_class("selected");
                row.add_css_class("hovered");
            } else {
                row.remove_css_class("selected");
                row.remove_css_class("hovered");
            }
        }
    }

    fn scroll_selected_into_view(&self) {
        let Some((_, row, _)) = self
            .row_widgets
            .iter()
            .find(|(idx, _, _)| *idx == self.selection)
        else {
            return;
        };
        let adj = self.scroll.vadjustment();
        let Some(bounds) = row.compute_bounds(&self.list_box) else {
            return;
        };
        let top = f64::from(bounds.y());
        let bot = top + f64::from(bounds.height());
        let view_top = adj.value();
        let view_h = adj.page_size();
        if view_h <= 0.0 {
            return;
        }
        if top < view_top {
            adj.set_value(top);
        } else if bot > view_top + view_h {
            adj.set_value((bot - view_h).max(0.0));
        }
    }
}

fn attach_action_row_controllers(row: &GtkBox, idx: usize) {
    let click = GestureClick::new();
    click.connect_pressed(move |_, _, _, _| {
        crate::panel::with_app_state(move |st| {
            st.actions_panel.selection = idx;
            st.run_selected_action_panel_item();
        });
    });
    row.add_controller(click);

    let motion = EventControllerMotion::new();
    // GTK emits enter/leave while rows are replaced inside apply_filter/hide; the state holder
    // already cleared hover when it owns the borrow.
    motion.connect_enter(move |_, _, _| {
        APP_STATE.with(|slot| {
            if let Some(rc) = slot.borrow().clone()
                && let Ok(mut st) = rc.try_borrow_mut()
            {
                st.actions_panel.set_hovered(Some(idx));
            }
        });
    });
    motion.connect_leave(move |_| {
        APP_STATE.with(|slot| {
            if let Some(rc) = slot.borrow().clone()
                && let Ok(mut st) = rc.try_borrow_mut()
                && st.actions_panel.hovered == Some(idx)
            {
                st.actions_panel.set_hovered(None);
            }
        });
    });
    row.add_controller(motion);
}

pub fn filter_actions(items: &[RowAction], wanted_lower: &str) -> Vec<RowAction> {
    if wanted_lower.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|a| a.title.to_lowercase().contains(wanted_lower))
        .cloned()
        .collect()
}

pub fn filter_open_with_apps(apps: &[OpenWithApp], wanted_lower: &str) -> Vec<OpenWithApp> {
    if wanted_lower.is_empty() {
        return apps.to_vec();
    }
    apps.iter()
        .filter(|a| a.name.to_lowercase().contains(wanted_lower))
        .cloned()
        .collect()
}

/// Lists applications registered for the file's MIME type, default first.
pub fn open_with_apps_for_path(path: &str) -> Vec<OpenWithApp> {
    let file = gio::File::for_path(path);
    let content_type = file
        .query_info(
            gio::FILE_ATTRIBUTE_STANDARD_CONTENT_TYPE,
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .ok()
        .and_then(|info| info.content_type())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "application/octet-stream".to_owned());

    let default_id = gio::AppInfo::default_for_type(&content_type, false)
        .and_then(|a| a.id())
        .map(|s| s.to_string());

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for app in gio::AppInfo::all_for_type(&content_type) {
        let id = app.id().map(|s| s.to_string()).unwrap_or_default();
        if !id.is_empty() && !seen.insert(id.clone()) {
            continue;
        }
        let is_default = default_id.as_deref() == Some(id.as_str()) && !id.is_empty();
        out.push(OpenWithApp {
            name: app.name().to_string(),
            is_default,
            app_info: app,
        });
    }
    out.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn action_icon_name(kind: RowActionKind) -> &'static str {
    match kind {
        RowActionKind::Activate => "media-playback-start-symbolic",
        RowActionKind::Pin | RowActionKind::PinClip => "view-pin-symbolic",
        RowActionKind::Unpin | RowActionKind::UnpinClip => "view-pin-symbolic",
        RowActionKind::HideSuggestion | RowActionKind::DisableItem => "action-unavailable-symbolic",
        RowActionKind::MoveUp => "go-up-symbolic",
        RowActionKind::MoveDown => "go-down-symbolic",
        RowActionKind::CopyName
        | RowActionKind::CopyPath
        | RowActionKind::CopyAppPath
        | RowActionKind::CopyAppId
        | RowActionKind::CopyUrl
        | RowActionKind::CopyLink
        | RowActionKind::CopyQrText => "edit-copy-symbolic",
        RowActionKind::DeleteClip
        | RowActionKind::DeleteCalcEntry
        | RowActionKind::MoveToTrash
        | RowActionKind::DeleteRecentClips
        | RowActionKind::DeleteWebPage => "user-trash-symbolic",
        RowActionKind::OpenWith => "document-open-symbolic",
        RowActionKind::OpenInTerminal => "utilities-terminal-symbolic",
        RowActionKind::OpenInBrowser => "web-browser-symbolic",
        RowActionKind::Duplicate => "edit-copy-symbolic",
        RowActionKind::Share => "document-send-symbolic",
        RowActionKind::ExcludeFromIndex => "list-remove-symbolic",
        RowActionKind::ResetRanking => "view-refresh-symbolic",
        RowActionKind::ShowCalcHistory => "accessories-calculator-symbolic",
        RowActionKind::AddAlias | RowActionKind::SetHotkey | RowActionKind::ConfigurePlugin => {
            "preferences-system-symbolic"
        }
        RowActionKind::EditQuicklink | RowActionKind::RenameClip | RowActionKind::EditClip => {
            "document-edit-symbolic"
        }
        RowActionKind::QuickLook | RowActionKind::ShowInfo => "dialog-information-symbolic",
        RowActionKind::ShowQrCode => "view-grid-symbolic",
        RowActionKind::SaveAsSnippet | RowActionKind::SaveAsQuicklink => "document-save-symbolic",
        RowActionKind::QuitApp | RowActionKind::ForceQuitApp => "application-exit-symbolic",
        RowActionKind::RestartApp => "view-refresh-symbolic",
        RowActionKind::PasteAs => "edit-paste-symbolic",
        _ => "system-run-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_core::row_actions::{RowAction, RowActionKind};

    #[test]
    fn filters_actions_case_insensitively() {
        let items = vec![
            RowAction::other(RowActionKind::CopyName, None, "Copy Name"),
            RowAction::other(RowActionKind::MoveToTrash, None, "Move to Trash"),
            RowAction::other(RowActionKind::OpenInTerminal, None, "Open in Terminal"),
        ];
        let matched = filter_actions(&items, "trash");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].kind, RowActionKind::MoveToTrash);
        assert_eq!(filter_actions(&items, "").len(), 3);
    }
}
