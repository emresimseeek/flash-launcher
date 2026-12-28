//! Calendar window sidebar (mini month, account/calendar list, footer) and toolbar.

use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Image, Label, Orientation, PolicyType, ScrolledWindow,
    WindowHandle,
};

use super::CalendarState;
use super::css;
use super::glyphs;
use super::model::{self, CalendarViewMode};
use crate::settings::{SettingsFocus, SettingsPage, SettingsTarget};
use crate::theme;

impl CalendarState {
    pub(super) fn build_sidebar(self: &Rc<Self>) -> GtkBox {
        let p = theme::current_palette();
        let (today, _) = self.effective_now();
        let anchor = self.anchor_date.get();
        let mode = self.view_mode.get();

        let sb = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(css::SIDEBAR_WIDTH)
            .hexpand(false)
            .vexpand(true)
            .css_classes(["flash-cal-sidebar"])
            .build();

        // Traffic lights
        let tbar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(9)
            .valign(Align::Center)
            .css_classes(["flash-cal-traffic"])
            .build();
        for (cls, act) in [("close", 0), ("min", 1), ("max", 2)] {
            let b = Button::builder()
                .width_request(14)
                .height_request(14)
                .valign(Align::Center)
                .halign(Align::Center)
                .css_classes(["flash-cal-dot", cls])
                .build();
            let w = self.window.clone();
            b.connect_clicked(move |_| match act {
                0 => w.close(),
                1 => w.minimize(),
                _ => {
                    if w.is_maximized() {
                        w.unmaximize();
                    } else {
                        w.maximize();
                    }
                }
            });
            tbar.append(&b);
        }
        sb.append(&WindowHandle::builder().child(&tbar).build());

        let inner = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SIDEBAR_SECTION_GAP as i32)
            .margin_start(css::SIDEBAR_PAD_H as i32)
            .margin_end(css::SIDEBAR_PAD_H as i32)
            .vexpand(true)
            .build();

        // Mini month
        let mm = self.mini_month.get();
        let mini = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .build();
        let mhead = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Center)
            .build();
        mhead.append(
            &Label::builder()
                .label(format!("{} {}", mm.month_name(), mm.year))
                .xalign(0.0)
                .hexpand(true)
                .margin_start(css::SIDEBAR_ROW_PAD_H as i32)
                .css_classes(["flash-cal-mini-title"])
                .build(),
        );
        for (glyph_name, delta) in [("chevron-up", -1), ("chevron-down", 1)] {
            let b = Button::builder()
                .css_classes(["flash-cal-icon-btn"])
                .build();
            let img = Image::builder()
                .pixel_size(11)
                .width_request(11)
                .height_request(11)
                .build();
            if let Some(tex) =
                crate::settings::icons::ui_glyph_texture(glyph_name, p.text_tertiary, 1.0, 11)
            {
                img.set_paintable(Some(&tex));
            }
            b.set_child(Some(&img));
            let st_c = self.clone();
            b.connect_clicked(move |_| {
                st_c.mini_month
                    .set(st_c.mini_month.get().shift_months(delta));
                st_c.refresh_view();
            });
            mhead.append(&b);
        }
        mini.append(&mhead);

        let dow_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .homogeneous(true)
            .build();
        for dow in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
            dow_row.append(
                &Label::builder()
                    .label(dow)
                    .halign(Align::Center)
                    .height_request(css::MINI_CELL_SIZE)
                    .css_classes(["flash-cal-mini-dow"])
                    .build(),
            );
        }
        mini.append(&dow_row);

        let grid_rows = model::mini_month_grid(mm);
        for row in grid_rows {
            let is_shown_week =
                mode != CalendarViewMode::Day && row.iter().any(|c| c.date == anchor);
            let rbox = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .homogeneous(true)
                .css_classes(if is_shown_week {
                    vec!["flash-cal-mini-week", "active"]
                } else {
                    vec!["flash-cal-mini-week"]
                })
                .build();
            for cell in row {
                let mut cls = vec!["flash-cal-mini-day"];
                if !cell.in_month {
                    cls.push("out");
                }
                if cell.date == today {
                    cls.push("today");
                } else if cell.date == anchor && mode == CalendarViewMode::Day {
                    cls.push("anchor");
                }
                let db = Button::builder()
                    .label(cell.date.day.to_string())
                    .css_classes(cls)
                    .build();
                let st_c = self.clone();
                let d = cell.date;
                db.connect_clicked(move |_| {
                    st_c.anchor_date.set(d);
                    st_c.mini_month.set(d);
                    st_c.refresh_view();
                });
                rbox.append(&db);
            }
            mini.append(&rbox);
        }
        inner.append(&mini);

        // Accounts & calendars list
        let list = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12)
            .build();
        let accounts = self.accounts.borrow();
        let sources = self.sources.borrow();
        for acc in accounts.iter() {
            let group = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(2)
                .build();
            let head = if acc.address.is_empty() {
                acc.provider.display_name()
            } else {
                acc.address.as_str()
            };
            group.append(
                &Label::builder()
                    .label(head)
                    .xalign(0.0)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .margin_bottom(2)
                    .css_classes(["flash-cal-account-head"])
                    .build(),
            );
            for src in sources.iter().filter(|s| s.account_id == acc.account_id) {
                let row = Button::builder()
                    .css_classes(["flash-cal-source-row"])
                    .build();
                let h = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(8)
                    .valign(Align::Center)
                    .build();
                let hex = src.color_hex.trim().trim_start_matches('#');
                let rgb = u32::from_str_radix(hex, 16).unwrap_or(p.accent_fill);
                let chk = Image::builder()
                    .pixel_size(css::CHECK_SIZE)
                    .width_request(css::CHECK_SIZE)
                    .height_request(css::CHECK_SIZE)
                    .build();
                if let Some(tex) =
                    glyphs::source_checkbox(rgb, src.is_shown(), p.text_tertiary, css::CHECK_SIZE)
                {
                    chk.set_paintable(Some(&tex));
                }
                h.append(&chk);
                h.append(
                    &Label::builder()
                        .label(&src.name)
                        .xalign(0.0)
                        .ellipsize(gtk4::pango::EllipsizeMode::End)
                        .build(),
                );
                row.set_child(Some(&h));
                let st_c = self.clone();
                let src_c = src.clone();
                row.connect_clicked(move |_| st_c.toggle_source(&src_c));
                group.append(&row);
            }
            list.append(&group);
        }

        let add_btn = Button::builder()
            .label("+  Add calendar account")
            .css_classes(["flash-cal-source-row"])
            .build();
        {
            let st_c = self.clone();
            add_btn.connect_clicked(move |_| {
                if let Some(app) = st_c.window.application() {
                    let target = SettingsTarget {
                        page: SettingsPage::Calendar,
                        item: None,
                        focus: SettingsFocus::None,
                    };
                    crate::settings::open_with_panel_at(&app, &st_c.core, target);
                }
            });
        }
        list.append(&add_btn);

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .css_classes(["flash-cal-scroll"])
            .child(&list)
            .build();
        inner.append(&scroll);
        sb.append(&inner);

        // Sidebar footer (refresh + settings gear)
        let foot = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .margin_start(css::SIDEBAR_PAD_H as i32)
            .margin_end(css::SIDEBAR_PAD_H as i32)
            .margin_bottom(10)
            .build();
        let ref_btn = icon_btn("refresh", p.text_secondary, "Refresh Calendars");
        {
            let st_c = self.clone();
            ref_btn.connect_clicked(move |_| {
                let _ = st_c.core.calendar_refresh();
                st_c.reload_from_core();
                st_c.refresh_view();
            });
        }
        foot.append(&ref_btn);
        foot.append(&GtkBox::builder().hexpand(true).build());
        let gear_btn = icon_btn("gear", p.text_secondary, "Calendar Settings");
        {
            let st_c = self.clone();
            gear_btn.connect_clicked(move |_| {
                if let Some(app) = st_c.window.application() {
                    let target = SettingsTarget {
                        page: SettingsPage::Calendar,
                        item: None,
                        focus: SettingsFocus::None,
                    };
                    crate::settings::open_with_panel_at(&app, &st_c.core, target);
                }
            });
        }
        foot.append(&gear_btn);
        sb.append(&foot);
        sb
    }

    pub(super) fn build_toolbar(self: &Rc<Self>) -> GtkBox {
        let p = theme::current_palette();
        let anchor = self.anchor_date.get();
        let mode = self.view_mode.get();

        let bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::GROUP_GAP as i32)
            .valign(Align::Center)
            .css_classes(["flash-cal-toolbar"])
            .build();

        let sb_btn = icon_btn("sidebar", p.text_secondary, "Toggle Sidebar ([)");
        {
            let st_c = self.clone();
            sb_btn.connect_clicked(move |_| {
                st_c.sidebar_collapsed.set(!st_c.sidebar_collapsed.get());
                st_c.refresh_view();
            });
        }
        bar.append(&sb_btn);

        let title_group = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(5)
            .valign(Align::BaselineCenter)
            .margin_start(4)
            .build();
        title_group.append(
            &Label::builder()
                .label(anchor.month_name())
                .css_classes(["flash-cal-month-title"])
                .build(),
        );
        title_group.append(
            &Label::builder()
                .label(anchor.year.to_string())
                .css_classes(["flash-cal-year-title"])
                .build(),
        );
        if mode != CalendarViewMode::Day {
            title_group.append(
                &Label::builder()
                    .label(format!("W{}", anchor.iso_week_number()))
                    .margin_start(3)
                    .css_classes(["flash-cal-week-badge"])
                    .build(),
            );
        }
        bar.append(&title_group);
        bar.append(&GtkBox::builder().hexpand(true).build());

        // Search field
        let s_wrap = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .width_request(css::SEARCH_WIDTH)
            .hexpand(false)
            .halign(Align::End)
            .valign(Align::Center)
            .css_classes(["flash-cal-search-wrap"])
            .build();
        let s_img = Image::builder()
            .pixel_size(12)
            .width_request(12)
            .height_request(12)
            .build();
        if let Some(tex) =
            crate::settings::icons::ui_glyph_texture("search", p.text_tertiary, 1.0, 12)
        {
            s_img.set_paintable(Some(&tex));
        }
        let s_entry = Entry::builder()
            .placeholder_text("Search")
            .text(&*self.search_query.borrow())
            .has_frame(false)
            .hexpand(true)
            .width_chars(10)
            .css_classes(["flash-cal-search-entry"])
            .build();
        {
            let st_c = self.clone();
            s_entry.connect_changed(move |e| {
                *st_c.search_query.borrow_mut() = e.text().to_string();
                let st_r = st_c.clone();
                glib::idle_add_local_once(move || st_r.refresh_view());
            });
        }
        s_wrap.append(&s_img);
        s_wrap.append(&s_entry);
        *self.search_entry.borrow_mut() = Some(s_entry);
        bar.append(&s_wrap);

        // Mode switcher (Day | 5 Days | Week)
        let modes = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(0)
            .valign(Align::Center)
            .build();
        for &m in CalendarViewMode::ALL {
            let b = Button::builder()
                .label(m.title())
                .css_classes(if m == mode {
                    vec!["flash-cal-mode-btn", "active"]
                } else {
                    vec!["flash-cal-mode-btn"]
                })
                .build();
            let st_c = self.clone();
            b.connect_clicked(move |_| {
                st_c.view_mode.set(m);
                st_c.refresh_view();
            });
            modes.append(&b);
        }
        bar.append(&modes);

        let today_btn = Button::builder()
            .label("Today")
            .valign(Align::Center)
            .css_classes(["flash-cal-today-btn"])
            .build();
        {
            let st_c = self.clone();
            today_btn.connect_clicked(move |_| {
                let (today, _) = st_c.effective_now();
                st_c.anchor_date.set(today);
                st_c.mini_month.set(today);
                st_c.refresh_view();
            });
        }
        bar.append(&today_btn);

        for (glyph_name, dir) in [("chevron-left", -1i64), ("chevron-right", 1i64)] {
            let b = Button::builder()
                .css_classes(["flash-cal-icon-btn"])
                .build();
            let img = Image::builder()
                .pixel_size(12)
                .width_request(12)
                .height_request(12)
                .build();
            if let Some(tex) =
                crate::settings::icons::ui_glyph_texture(glyph_name, p.text_secondary, 1.0, 12)
            {
                img.set_paintable(Some(&tex));
            }
            b.set_child(Some(&img));
            let st_c = self.clone();
            b.connect_clicked(move |_| {
                let step = if st_c.view_mode.get() == CalendarViewMode::Day {
                    dir
                } else {
                    dir * 7
                };
                st_c.anchor_date.set(st_c.anchor_date.get().add_days(step));
                st_c.mini_month.set(st_c.anchor_date.get());
                st_c.refresh_view();
            });
            bar.append(&b);
        }

        let new_btn = Button::builder()
            .css_classes(["flash-cal-new-btn"])
            .valign(Align::Center)
            .build();
        let nr = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(4)
            .valign(Align::Center)
            .build();
        let p_img = Image::builder()
            .pixel_size(11)
            .width_request(11)
            .height_request(11)
            .build();
        if let Some(tex) = glyphs::glyph("plus", p.accent_text, 1.0, 11) {
            p_img.set_paintable(Some(&tex));
        }
        nr.append(&p_img);
        nr.append(&Label::builder().label("New").build());
        new_btn.set_child(Some(&nr));
        {
            let st_c = self.clone();
            new_btn.connect_clicked(move |_| st_c.open_create_sheet());
        }
        bar.append(&new_btn);
        bar
    }
}

fn icon_btn(name: &str, rgb: u32, tip: &str) -> Button {
    let b = Button::builder()
        .tooltip_text(tip)
        .valign(Align::Center)
        .css_classes(["flash-cal-icon-btn"])
        .build();
    let img = Image::builder()
        .pixel_size(14)
        .width_request(14)
        .height_request(14)
        .build();
    if let Some(tex) = glyphs::glyph(name, rgb, 1.0, 14) {
        img.set_paintable(Some(&tex));
    }
    b.set_child(Some(&img));
    b
}
