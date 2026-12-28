//! Row widget rendering, icon selection, keycaps, match highlighting, and offscreen snapshotting.

use std::collections::HashSet;
use std::time::Duration;

use flash_core::abi::Pick;
use gtk4::gdk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, EventControllerMotion, GestureClick, Image, Label, Orientation, Overlay,
    Snapshot, WidgetPaintable,
};
use gtk4_layer_shell::LayerShell;

use crate::ScreenshotOptions;
use crate::block::{ResultRow, kind, utf16_ranges_to_utf8};
use crate::icons::{ARTWORK_SHARE, CommandIcon};
use crate::monitor::{self, WindowSizePreset};
use crate::panel::{
    APP_STATE, ActiveScope, PanelApp, REFERENCE_MONITOR_HEIGHT, REFERENCE_MONITOR_WIDTH,
};
use crate::theme;
use crate::tokens;

/// `LauncherController.swift`: `static let digitRows = 9` (rows 1–9 carry digit keycaps).
const DIGIT_ROWS: usize = 9;
/// `FlashCommandIconArt+Machined.swift`: machined symbol occupies 54% of the squircle tile.
const MACHINED_SYMBOL_SHARE: f64 = 0.54 * ARTWORK_SHARE;
/// Keycap prefix matching macOS `ShortcutText.swift` (`⌘`); triggered by Super or Ctrl on Linux.
pub const DIGIT_KEYCAP_PREFIX: &str = "⌘";
/// Comparison picture canvas matching `design/screenshots/launcher-hero.png` (1080×720).
const SCREENSHOT_CANVAS_WIDTH: i32 = 1080;
const SCREENSHOT_CANVAS_HEIGHT: i32 = 720;
/// Blur radius and panel drop shadow used only for `--screenshot --backdrop` (not the live app).
const SCREENSHOT_BACKDROP_BLUR: f64 = 48.0;
const SCREENSHOT_PANEL_SHADOW_RADIUS: f32 = 40.0;
const SCREENSHOT_PANEL_SHADOW_OFFSET_Y: f32 = 18.0;
const SCREENSHOT_PANEL_SHADOW_ALPHA_DARK: f32 = 0.55;
const SCREENSHOT_PANEL_SHADOW_ALPHA_LIGHT: f32 = 0.20;
/// Settle wait before snapshotting mapped widgets so fonts, layout, and search results are ready.
const SCREENSHOT_SETTLE_MS: u64 = 350;

pub fn make_keycap(glyph: &str, ghost: bool) -> Label {
    Label::builder()
        .label(glyph)
        .halign(Align::Center)
        .valign(Align::Center)
        .css_classes(if ghost {
            vec!["flash-keycap", "ghost"]
        } else {
            vec!["flash-keycap"]
        })
        .build()
}

pub fn apply_match_attributes(label: &Label, text: &str, matches: &[(u16, u16)]) {
    let ranges = utf16_ranges_to_utf8(text, matches);
    if ranges.is_empty() {
        return;
    }
    let attrs = pango::AttrList::new();
    for (start, end) in ranges {
        let mut attr = pango::AttrInt::new_weight(pango::Weight::Semibold);
        attr.set_start_index(start as u32);
        attr.set_end_index(end as u32);
        attrs.insert(attr);
    }
    label.set_attributes(Some(&attrs));
}

pub fn key_digit(keyval: gdk::Key) -> Option<u8> {
    match keyval {
        gdk::Key::_1 => Some(1),
        gdk::Key::_2 => Some(2),
        gdk::Key::_3 => Some(3),
        gdk::Key::_4 => Some(4),
        gdk::Key::_5 => Some(5),
        gdk::Key::_6 => Some(6),
        gdk::Key::_7 => Some(7),
        gdk::Key::_8 => Some(8),
        gdk::Key::_9 => Some(9),
        _ => None,
    }
}

impl PanelApp {
    pub(crate) fn build_row_widget(
        &self,
        row_idx: usize,
        row: &ResultRow,
        selected: bool,
        display: Option<&gdk::Display>,
        icon_px: i32,
        shared_titles: &HashSet<&str>,
    ) -> (GtkBox, GtkBox, Label, Label) {
        let row_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .height_request(tokens::launcher::ROW_HEIGHT as i32)
            .css_classes(if selected {
                vec!["flash-row", "selected"]
            } else {
                vec!["flash-row"]
            })
            .build();

        let icon_widget = self.build_row_icon(row, display, icon_px);
        row_box.append(&icon_widget);

        let text_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .hexpand(true)
            .valign(Align::Center)
            .build();

        let title_lbl = Label::builder()
            .label(&row.title)
            .xalign(0.0)
            .ellipsize(if row.is_file_or_folder() {
                pango::EllipsizeMode::Middle
            } else {
                pango::EllipsizeMode::End
            })
            .valign(Align::Center)
            .css_classes(["flash-row-title"])
            .build();
        apply_match_attributes(&title_lbl, &row.title, &row.matches);
        text_box.append(&title_lbl);

        let sub_text = if (row.kind == kind::APP && !shared_titles.contains(row.title.as_str()))
            || self.scope == ActiveScope::Files
        {
            ""
        } else {
            row.subtitle.as_str()
        };
        let subtitle_lbl = Label::builder()
            .label(sub_text)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::Middle)
            .valign(Align::Center)
            .visible(!sub_text.is_empty())
            .css_classes(["flash-row-subtitle"])
            .build();
        text_box.append(&subtitle_lbl);
        row_box.append(&text_box);

        let kind_text = if !row.accessory.is_empty() {
            row.accessory.as_str()
        } else if (self.scope == ActiveScope::Clipboard && row.kind == kind::CLIP)
            || (self.scope == ActiveScope::Files && row.is_file_or_folder())
        {
            ""
        } else {
            row.kind_label()
        };
        let kind_lbl = Label::builder()
            .label(kind_text)
            .xalign(1.0)
            .valign(Align::Center)
            .css_classes(["flash-row-kind"])
            .build();
        row_box.append(&kind_lbl);

        // Reserved keycap slot keeps kind labels aligned across all rows.
        let keycap_slot = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::End)
            .valign(Align::Center)
            .width_request(theme::ROW_KEYCAP_WIDTH as i32)
            .css_classes(["flash-keycap-slot"])
            .build();
        if row_idx < DIGIT_ROWS {
            let cap = make_keycap(&format!("{DIGIT_KEYCAP_PREFIX}{}", row_idx + 1), false);
            keycap_slot.append(&cap);
        }
        keycap_slot.set_opacity(if selected && row_idx < DIGIT_ROWS {
            1.0
        } else {
            0.0
        });
        row_box.append(&keycap_slot);

        // Click to select / double-click to activate.
        let click = GestureClick::new();
        click.connect_pressed(move |_, n_press, _, _| {
            crate::panel::with_app_state(move |st| {
                st.select_row(row_idx);
                if n_press >= 2 {
                    st.activate_selected(Pick::Primary);
                }
            });
        });
        row_box.add_controller(click);

        // Hover highlight (does not move keyboard selection, matching macOS).
        let motion = EventControllerMotion::new();
        // GTK sends these inside our own call when it removes a row under the pointer or hides the
        // window. The state is taken then, and whoever holds it has already cleared the hover.
        motion.connect_enter(move |_, _, _| {
            APP_STATE.with(|slot| {
                if let Some(rc) = slot.borrow().clone()
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    st.set_hovered(Some(row_idx));
                }
            });
        });
        motion.connect_leave(move |_| {
            APP_STATE.with(|slot| {
                if let Some(rc) = slot.borrow().clone()
                    && let Ok(mut st) = rc.try_borrow_mut()
                    && st.hovered_row == Some(row_idx)
                {
                    st.set_hovered(None);
                }
            });
        });
        row_box.add_controller(motion);

        (row_box, keycap_slot, subtitle_lbl, kind_lbl)
    }

    pub(crate) fn build_row_icon(
        &self,
        row: &ResultRow,
        display: Option<&gdk::Display>,
        icon_px: i32,
    ) -> gtk4::Widget {
        if row.kind == kind::COLOR
            && let Some(tex) = self.icons.color_swatch_texture(&row.icon_key, icon_px)
        {
            return Image::builder()
                .paintable(&tex)
                .pixel_size(icon_px)
                .width_request(icon_px)
                .height_request(icon_px)
                .valign(Align::Center)
                .build()
                .upcast();
        }
        if let Some(icon_name) = row.icon_key.strip_prefix("xdg:")
            && let Some(disp) = display
            && let Some(tex) = self.icons.app_icon_texture(disp, icon_name, icon_px)
        {
            return Image::builder()
                .paintable(&tex)
                .pixel_size(icon_px)
                .width_request(icon_px)
                .height_request(icon_px)
                .valign(Align::Center)
                .build()
                .upcast();
        }
        if row.kind == kind::QUICKLINK
            && let Some(tex) = self.favicons.texture_or_load(&row.subtitle)
        {
            return Image::builder()
                .paintable(&tex)
                .pixel_size(icon_px)
                .width_request(icon_px)
                .height_request(icon_px)
                .valign(Align::Center)
                .build()
                .upcast();
        }
        let file_icon = if matches!(row.kind, kind::PLUGIN | kind::PLUGIN_ITEM) {
            self.icons.plugin_texture(&row.icon_key)
        } else {
            self.icons.store_path_texture(&row.icon_key)
        };
        if let Some(tex) = file_icon {
            return Image::builder()
                .paintable(&tex)
                .pixel_size(icon_px)
                .width_request(icon_px)
                .height_request(icon_px)
                .valign(Align::Center)
                .build()
                .upcast();
        }
        if let Some(cmd_icon) = CommandIcon::for_row(row) {
            if let CommandIcon::Machined(lucide_name) = cmd_icon
                && let Some(base) = self.icons.machined_base_texture(icon_px)
            {
                let overlay = Overlay::builder()
                    .width_request(icon_px)
                    .height_request(icon_px)
                    .valign(Align::Center)
                    .build();
                let bg = Image::builder()
                    .paintable(&base)
                    .pixel_size(icon_px)
                    .build();
                overlay.set_child(Some(&bg));
                let sym_px = (f64::from(icon_px) * MACHINED_SYMBOL_SHARE).round() as i32;
                if let Some(sym) = self.icons.lucide_texture(lucide_name, sym_px) {
                    let fg = Image::builder()
                        .paintable(&sym)
                        .pixel_size(sym_px)
                        .halign(Align::Center)
                        .valign(Align::Center)
                        .build();
                    overlay.add_overlay(&fg);
                }
                return overlay.upcast();
            }
            if let CommandIcon::Tinted(tone, lucide_name) = cmd_icon
                && let Some(base) = self.icons.tone_tile_texture(tone, icon_px)
            {
                let overlay = Overlay::builder()
                    .width_request(icon_px)
                    .height_request(icon_px)
                    .valign(Align::Center)
                    .build();
                overlay.set_child(Some(
                    &Image::builder()
                        .paintable(&base)
                        .pixel_size(icon_px)
                        .build(),
                ));
                let sym_px = (f64::from(icon_px) * MACHINED_SYMBOL_SHARE).round() as i32;
                if let Some(sym) = self.icons.lucide_white_texture(lucide_name, sym_px) {
                    overlay.add_overlay(
                        &Image::builder()
                            .paintable(&sym)
                            .pixel_size(sym_px)
                            .halign(Align::Center)
                            .valign(Align::Center)
                            .build(),
                    );
                }
                return overlay.upcast();
            }
            if let Some(tex) = self.icons.command_texture(cmd_icon, icon_px) {
                return Image::builder()
                    .paintable(&tex)
                    .pixel_size(icon_px)
                    .width_request(icon_px)
                    .height_request(icon_px)
                    .valign(Align::Center)
                    .build()
                    .upcast();
            }
        }
        if let Some(base) = self.icons.machined_base_texture(icon_px) {
            let overlay = Overlay::builder()
                .width_request(icon_px)
                .height_request(icon_px)
                .valign(Align::Center)
                .build();
            overlay.set_child(Some(
                &Image::builder()
                    .paintable(&base)
                    .pixel_size(icon_px)
                    .build(),
            ));
            let sym_px = (f64::from(icon_px) * MACHINED_SYMBOL_SHARE).round() as i32;
            if let Some(sym) = self.icons.lucide_texture("command", sym_px) {
                overlay.add_overlay(
                    &Image::builder()
                        .paintable(&sym)
                        .pixel_size(sym_px)
                        .halign(Align::Center)
                        .valign(Align::Center)
                        .build(),
                );
            }
            return overlay.upcast();
        }
        GtkBox::builder()
            .width_request(icon_px)
            .height_request(icon_px)
            .build()
            .upcast()
    }

    pub(crate) fn sync_row_styles(&self) {
        for (idx, row_box, keycap_slot, _, _) in &self.row_widgets {
            let is_sel = self.selected_row == Some(*idx);
            let is_hov = !is_sel && self.hovered_row == Some(*idx);
            if is_sel {
                row_box.add_css_class("selected");
                row_box.remove_css_class("hovered");
            } else if is_hov {
                row_box.remove_css_class("selected");
                row_box.add_css_class("hovered");
            } else {
                row_box.remove_css_class("selected");
                row_box.remove_css_class("hovered");
            }
            keycap_slot.set_opacity(if is_sel && *idx < DIGIT_ROWS {
                1.0
            } else {
                0.0
            });
        }
    }

    pub(crate) fn scroll_selected_into_view(&self) {
        let Some(sel) = self.selected_row else {
            return;
        };
        let Some((_, row_box, _, _, _)) = self.row_widgets.iter().find(|(i, _, _, _, _)| *i == sel)
        else {
            return;
        };
        let adj = self.scroll.vadjustment();
        let Some(bounds) = row_box.compute_bounds(&self.list_box) else {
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
        } else if bot > view_top + view_h - theme::LIST_BOTTOM_INSET {
            adj.set_value((bot - view_h + theme::LIST_BOTTOM_INSET).max(0.0));
        }
    }

    /// Renders the launcher panel via `WidgetPaintable` + `gsk::CairoRenderer` to a PNG file.
    /// When `opts.backdrop` is given, renders a comparison picture with the blurred backdrop
    /// behind the centered panel and its drop shadow (never used by the running app).
    pub fn render_screenshot(
        state: &std::rc::Rc<std::cell::RefCell<Self>>,
        opts: &ScreenshotOptions,
    ) -> Result<(), String> {
        let (work_w, work_h) = match (opts.sim_work_width, opts.sim_work_height) {
            (Some(w), Some(h)) => (w, h),
            _ => {
                if let Some(display) = gdk::Display::default()
                    && let Ok(info) = monitor::resolve_monitor(&display, opts.monitor.as_deref())
                {
                    (info.work_width, info.work_height)
                } else {
                    (REFERENCE_MONITOR_WIDTH, REFERENCE_MONITOR_HEIGHT)
                }
            }
        };
        let geom = monitor::responsive_panel_geometry(work_w, work_h, WindowSizePreset::Default);
        let (window, panel, app) = {
            let mut st = state.borrow_mut();
            if let Some(settings) = gtk4::Settings::default() {
                settings.set_gtk_cursor_blink(false);
            }
            if st.window.is_layer_window()
                && let Some(display) = gdk::Display::default()
            {
                let info = monitor::resolve_monitor(&display, opts.monitor.as_deref())?;
                st.window.set_monitor(Some(&info.monitor));
                st.window.set_default_size(info.out_width, info.out_height);
            }
            if let Some(ref query) = opts.query
                && !query.is_empty()
            {
                st.set_query_text(query);
                st.submit_search();
            }
            st.panel.set_margin_start(0);
            st.panel.set_margin_top(0);
            st.panel.set_size_request(geom.width, geom.height);
            if !st.window.is_layer_window() {
                st.window.set_default_size(geom.width, geom.height);
            }
            st.window.present();
            st.entry.grab_focus();
            st.entry.select_region(0, 0);
            st.entry.set_position(-1);
            st.hovered_row = None;
            st.selected_row = if st.layout.row_count() > 0 {
                Some(0)
            } else {
                None
            };
            st.sync_row_styles();
            st.update_footer();
            (st.window.clone(), st.panel.clone(), st.app.clone())
        };

        let opts_owned = opts.clone();
        let state_cb = state.clone();
        let error_slot: std::rc::Rc<std::cell::RefCell<Option<String>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let err_cb = error_slot.clone();
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let done_cb = done.clone();

        glib::timeout_add_local_once(Duration::from_millis(SCREENSHOT_SETTLE_MS), move || {
            {
                let Ok(mut st) = state_cb.try_borrow_mut() else {
                    *err_cb.borrow_mut() = Some("panel state busy during screenshot".to_owned());
                    window.set_visible(false);
                    done_cb.set(true);
                    app.quit();
                    return;
                };
                st.hovered_row = None;
                st.selected_row = if st.layout.row_count() > 0 {
                    Some(0)
                } else {
                    None
                };
                st.sync_row_styles();
                st.update_footer();
            }
            let ctx = glib::MainContext::default();
            for _ in 0..4 {
                while ctx.iteration(false) {}
            }
            let res = render_screenshot_frame(&panel, geom.width, geom.height, &opts_owned);
            if let Err(e) = res {
                *err_cb.borrow_mut() = Some(e);
            }
            window.set_visible(false);
            done_cb.set(true);
            app.quit();
        });

        let ctx = glib::MainContext::default();
        while !done.get() {
            ctx.iteration(true);
        }
        if let Some(err) = error_slot.borrow_mut().take() {
            return Err(err);
        }
        Ok(())
    }
}

fn render_screenshot_frame(
    panel: &GtkBox,
    panel_w: i32,
    panel_h: i32,
    opts: &ScreenshotOptions,
) -> Result<(), String> {
    let paintable = WidgetPaintable::new(Some(panel));
    let snapshot = Snapshot::new();
    let (out_w, out_h) = if let Some(ref backdrop_path) = opts.backdrop {
        let canvas_w = opts.canvas_width.unwrap_or(SCREENSHOT_CANVAS_WIDTH);
        let canvas_h = opts.canvas_height.unwrap_or(SCREENSHOT_CANVAS_HEIGHT);
        let cw = canvas_w as f32;
        let ch = canvas_h as f32;
        let tex = gdk::Texture::from_filename(backdrop_path)
            .map_err(|e| format!("Failed to load backdrop {}: {e}", backdrop_path.display()))?;
        let canvas_rect = graphene::Rect::new(0.0, 0.0, cw, ch);
        let pad = SCREENSHOT_BACKDROP_BLUR as f32;
        let bleed_rect = graphene::Rect::new(-pad, -pad, cw + pad * 2.0, ch + pad * 2.0);
        snapshot.push_clip(&canvas_rect);
        snapshot.push_blur(SCREENSHOT_BACKDROP_BLUR);
        snapshot.append_texture(&tex, &bleed_rect);
        snapshot.pop();
        snapshot.pop();

        let px = ((cw - panel_w as f32) / 2.0).round();
        let py = ((ch - panel_h as f32) / 2.0).round();
        let panel_rect = graphene::Rect::new(px, py, panel_w as f32, panel_h as f32);
        let rounded = gsk::RoundedRect::from_rect(panel_rect, tokens::radius::WINDOW as f32);
        let shadow_alpha = if opts.dark {
            SCREENSHOT_PANEL_SHADOW_ALPHA_DARK
        } else {
            SCREENSHOT_PANEL_SHADOW_ALPHA_LIGHT
        };
        let shadow = gsk::Shadow::new(
            gdk::RGBA::new(0.0, 0.0, 0.0, shadow_alpha),
            0.0,
            SCREENSHOT_PANEL_SHADOW_OFFSET_Y,
            SCREENSHOT_PANEL_SHADOW_RADIUS,
        );
        snapshot.push_shadow(&[shadow]);
        snapshot.push_rounded_clip(&rounded);
        // Do NOT call `window.set_visible(false)` before frame finishes; also wait one frame
        // after `present()` so WidgetPaintable has a valid frame buffer.
        let paint_snapshot = Snapshot::new();
        paintable.snapshot(&paint_snapshot, f64::from(panel_w), f64::from(panel_h));
        if let Some(panel_node) = paint_snapshot.to_node() {
            snapshot.save();
            snapshot.translate(&graphene::Point::new(px, py));
            snapshot.append_node(&panel_node);
            snapshot.restore();
        } else {
            eprintln!(
                "flash-linux: warning: panel paintable produced no render node ({}x{})",
                panel.width(),
                panel.height()
            );
        }
        snapshot.pop();
        snapshot.pop();
        (canvas_w, canvas_h)
    } else {
        paintable.snapshot(&snapshot, f64::from(panel_w), f64::from(panel_h));
        (panel_w, panel_h)
    };

    let node = snapshot
        .to_node()
        .ok_or_else(|| "Snapshot produced no render node".to_owned())?;
    let renderer = gsk::CairoRenderer::new();
    renderer
        .realize(None::<&gdk::Surface>)
        .map_err(|e| format!("CairoRenderer realize failed: {e}"))?;
    let rect = graphene::Rect::new(0.0, 0.0, out_w as f32, out_h as f32);
    let texture = renderer.render_texture(&node, Some(&rect));
    if let Some(parent) = opts.output.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    texture
        .save_to_png(&opts.output)
        .map_err(|e| format!("Failed to save screenshot PNG: {e}"))?;
    renderer.unrealize();
    Ok(())
}

#[cfg(test)]
pub(crate) fn assert_hover_under_pointer_survives(
    state: &std::rc::Rc<std::cell::RefCell<PanelApp>>,
) {
    let st = state.borrow_mut();
    let motion = st
        .list_box
        .observe_children()
        .into_iter()
        .flatten()
        .filter_map(|child| child.downcast::<gtk4::Widget>().ok())
        .flat_map(|row| {
            row.observe_controllers()
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        })
        .find_map(|c| c.downcast::<EventControllerMotion>().ok())
        .expect("a row that reacts to the pointer");
    motion.emit_by_name::<()>("enter", &[&1.0f64, &1.0f64]);
    motion.emit_by_name::<()>("leave", &[]);
    drop(st);

    motion.emit_by_name::<()>("enter", &[&1.0f64, &1.0f64]);
    assert!(state.borrow().hovered_row.is_some());
    motion.emit_by_name::<()>("leave", &[]);
    assert_eq!(state.borrow().hovered_row, None);
}
