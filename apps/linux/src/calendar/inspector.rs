//! Docked right Event Inspector pane (`CalendarEventInspectorView.swift`) and Create/Edit sheet.

use std::collections::BTreeMap;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Image, Label, Orientation, PolicyType, ScrolledWindow,
    TextView,
};

use crate::calendar::CalendarState;
use crate::calendar::css;
use crate::calendar::decode::CalEvent;
use crate::calendar::glyphs;
use crate::calendar::model;
use crate::theme;

pub fn build_inspector(state: &Rc<CalendarState>, ev: &CalEvent) -> GtkBox {
    let p = theme::current_palette();
    let offset_s = model::local_utc_offset_secs();

    let outer = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .width_request(css::INSPECTOR_WIDTH)
        .hexpand(false)
        .vexpand(true)
        .css_classes(["flash-cal-inspector"])
        .build();

    let content = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .margin_top(16)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();

    // Header badge + close button
    let head = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    let badge = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(5)
        .valign(Align::Center)
        .css_classes(["flash-cal-insp-badge"])
        .build();
    let dot_img = Image::builder()
        .pixel_size(css::DOT_SIZE)
        .width_request(css::DOT_SIZE)
        .height_request(css::DOT_SIZE)
        .build();
    if let Some(tex) = glyphs::dot(ev.color_rgb(p.accent_fill), css::DOT_SIZE) {
        dot_img.set_paintable(Some(&tex));
    }
    badge.append(&dot_img);
    badge.append(
        &Label::builder()
            .label(if ev.calendar_name.is_empty() {
                "Calendar"
            } else {
                &ev.calendar_name
            })
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build(),
    );
    head.append(&badge);
    head.append(&GtkBox::builder().hexpand(true).build());

    let close_btn = Button::builder()
        .tooltip_text("Close Inspector")
        .css_classes(["flash-cal-close-btn"])
        .build();
    let x_img = Image::builder()
        .pixel_size(11)
        .width_request(11)
        .height_request(11)
        .build();
    if let Some(tex) = crate::settings::icons::ui_glyph_texture("x", p.text_secondary, 1.0, 11) {
        x_img.set_paintable(Some(&tex));
    }
    close_btn.set_child(Some(&x_img));
    {
        let st_c = state.clone();
        close_btn.connect_clicked(move |_| {
            *st_c.selected_key.borrow_mut() = None;
            st_c.refresh_view();
        });
    }
    head.append(&close_btn);
    content.append(&head);

    // Event title
    content.append(
        &Label::builder()
            .label(if ev.title.is_empty() {
                "(No title)"
            } else {
                &ev.title
            })
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-cal-insp-title"])
            .build(),
    );

    // Schedule card
    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .css_classes(["flash-cal-insp-card"])
        .build();
    let sched_text = if ev.is_all_day() {
        format!("All day \u{00B7} {}", ev.start_date)
    } else {
        let (d, sm) = model::unix_to_day_mins(ev.start_s, offset_s);
        let (_, em) = model::unix_to_day_mins(ev.end_s, offset_s);
        format!(
            "{}, {} {} \u{00B7} {} \u{2013} {}",
            d.weekday_short(),
            d.month_name(),
            d.day,
            model::format_hm(sm),
            model::format_hm(em)
        )
    };
    card.append(&icon_meta_row("clock", &sched_text, "flash-cal-insp-meta"));
    if !ev.location.is_empty() {
        card.append(&icon_meta_row("pin", &ev.location, "flash-cal-insp-muted"));
    }
    content.append(&card);

    // Primary actions
    if ev.has_join_url() {
        let join_btn = Button::builder()
            .label(model::meeting_service_title(&ev.join_url))
            .hexpand(true)
            .css_classes(["flash-cal-primary-btn"])
            .build();
        let url = ev.join_url.clone();
        join_btn.connect_clicked(move |_| {
            crate::actions::spawn_xdg_open_url(&url);
        });
        content.append(&join_btn);
    }

    let note_btn = Button::builder()
        .label("Open Meeting Note")
        .hexpand(true)
        .css_classes(["flash-cal-sec-btn"])
        .build();
    {
        let st_c = state.clone();
        note_btn.connect_clicked(move |_| {
            if let Some(app) = st_c.window.application() {
                crate::notes::open_daily(&app, std::sync::Arc::clone(&st_c.core));
            }
        });
    }
    content.append(&note_btn);

    // RSVP section
    if ev.can_respond() {
        let rsvp_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .homogeneous(true)
            .build();
        for &(op, label, resp_code) in &[
            ("accept", "Accept", 2u32),
            ("tentative", "Maybe", 3u32),
            ("decline", "Decline", 4u32),
        ] {
            let b = Button::builder()
                .label(label)
                .css_classes(if ev.response == resp_code {
                    vec!["flash-cal-rsvp-btn", "selected"]
                } else {
                    vec!["flash-cal-rsvp-btn"]
                })
                .build();
            let st_c = state.clone();
            let key = ev.item_key.clone();
            b.connect_clicked(move |_| {
                st_c.run_event_action(&key, op);
            });
            rsvp_row.append(&b);
        }
        content.append(&rsvp_row);
    }

    // Notes card
    if !ev.notes.is_empty() {
        let notes_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(4)
            .css_classes(["flash-cal-insp-card"])
            .build();
        notes_card.append(
            &Label::builder()
                .label(&ev.notes)
                .xalign(0.0)
                .wrap(true)
                .selectable(true)
                .css_classes(["flash-cal-insp-muted"])
                .build(),
        );
        content.append(&notes_card);
    }

    // Secondary actions
    content.append(&hairline());
    let sec_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let copy_btn = Button::builder()
        .label("Copy Details")
        .hexpand(true)
        .css_classes(["flash-cal-sec-btn"])
        .build();
    {
        let details = format!("{}\n{}", ev.title, sched_text);
        copy_btn.connect_clicked(move |_| {
            if let Some(d) = gtk4::gdk::Display::default() {
                d.clipboard().set_text(&details);
            }
        });
    }
    sec_row.append(&copy_btn);
    if !ev.web_url.is_empty() {
        let open_btn = Button::builder()
            .label("Open Web")
            .hexpand(true)
            .css_classes(["flash-cal-sec-btn"])
            .build();
        let url = ev.web_url.clone();
        open_btn.connect_clicked(move |_| {
            crate::actions::spawn_xdg_open_url(&url);
        });
        sec_row.append(&open_btn);
    }
    content.append(&sec_row);

    // Edit / Delete
    if ev.can_edit() {
        content.append(&hairline());
        let write_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .build();
        let edit_btn = Button::builder()
            .label("Edit")
            .hexpand(true)
            .css_classes(["flash-cal-sec-btn"])
            .build();
        {
            let st_c = state.clone();
            let ev_c = ev.clone();
            edit_btn.connect_clicked(move |_| {
                st_c.open_edit_sheet(&ev_c);
            });
        }
        let del_btn = Button::builder()
            .label(if ev.has_attendees() && ev.is_organizer() {
                "Cancel"
            } else {
                "Delete"
            })
            .hexpand(true)
            .css_classes(["flash-cal-danger-btn"])
            .build();
        {
            let st_c = state.clone();
            let key = ev.item_key.clone();
            del_btn.connect_clicked(move |_| {
                st_c.run_event_action(&key, "delete-confirmed");
                *st_c.selected_key.borrow_mut() = None;
                st_c.refresh_view();
            });
        }
        write_row.append(&edit_btn);
        write_row.append(&del_btn);
        content.append(&write_row);
    }

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .propagate_natural_width(false)
        .overlay_scrolling(true)
        .vexpand(true)
        .css_classes(["flash-cal-scroll"])
        .child(&content)
        .build();
    outer.append(&scroll);
    outer
}

/// Modal Create / Edit Event sheet overlay inside the Calendar window.
pub fn build_event_sheet(state: &Rc<CalendarState>, editing: Option<&CalEvent>) -> GtkBox {
    let offset_s = model::local_utc_offset_secs();
    let (today, now_mins) = state.effective_now();
    let start_default = editing
        .map(|e| {
            let (d, m) = model::unix_to_day_mins(e.start_s, offset_s);
            format!("{} {}", d.iso(), model::format_hm(m))
        })
        .unwrap_or_else(|| {
            let next_slot = ((now_mins + 29) / 30) * 30;
            format!("{} {}", today.iso(), model::format_hm(next_slot))
        });
    let end_default = editing
        .map(|e| {
            let (d, m) = model::unix_to_day_mins(e.end_s, offset_s);
            format!("{} {}", d.iso(), model::format_hm(m))
        })
        .unwrap_or_else(|| {
            let next_slot = ((now_mins + 29) / 30) * 30 + 30;
            format!(
                "{} {}",
                today.iso(),
                model::format_hm(next_slot.min(23 * 60 + 59))
            )
        });

    let scrim = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .halign(Align::Fill)
        .valign(Align::Fill)
        .css_classes(["flash-cal-sheet-scrim"])
        .build();

    let sheet = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .width_request(420)
        .halign(Align::Center)
        .valign(Align::Center)
        .css_classes(["flash-cal-sheet"])
        .build();

    sheet.append(
        &Label::builder()
            .label(if editing.is_some() {
                "Edit Event"
            } else {
                "New Event"
            })
            .xalign(0.0)
            .css_classes(["flash-cal-sheet-title"])
            .build(),
    );

    let title_e = field_row(
        &sheet,
        "Title",
        editing.map_or("", |e| e.title.as_str()),
        "Event title",
    );
    let start_e = field_row(
        &sheet,
        "Starts (YYYY-MM-DD HH:MM)",
        &start_default,
        "2026-12-28 10:00",
    );
    let end_e = field_row(
        &sheet,
        "Ends (YYYY-MM-DD HH:MM)",
        &end_default,
        "2026-12-28 10:30",
    );
    let all_day_val = std::rc::Rc::new(std::cell::Cell::new(
        editing.is_some_and(CalEvent::is_all_day),
    ));
    let all_day_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Center)
        .build();
    all_day_row.append(
        &Label::builder()
            .label("All day")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-cal-field-label"])
            .build(),
    );
    let all_day_cb = all_day_val.clone();
    let all_day_sw = crate::settings::kit::switch(all_day_val.get(), move |on| {
        all_day_cb.set(on);
    });
    all_day_row.append(&all_day_sw);
    sheet.append(&all_day_row);
    let loc_e = field_row(
        &sheet,
        "Location",
        editing.map_or("", |e| e.location.as_str()),
        "Add location or link",
    );

    sheet.append(
        &Label::builder()
            .label("Notes")
            .xalign(0.0)
            .css_classes(["flash-cal-field-label"])
            .build(),
    );
    let notes_tv = TextView::builder()
        .wrap_mode(gtk4::WrapMode::WordChar)
        .top_margin(6)
        .bottom_margin(6)
        .left_margin(8)
        .right_margin(8)
        .height_request(76)
        .css_classes(["flash-cal-textview"])
        .build();
    if let Some(ev) = editing {
        notes_tv.buffer().set_text(&ev.notes);
    }
    sheet.append(&notes_tv);

    let err_lbl = Label::builder()
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(["flash-settings-note-error"])
        .build();
    sheet.append(&err_lbl);

    let btn_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::End)
        .build();
    let cancel_btn = Button::builder()
        .label("Cancel")
        .css_classes(["flash-cal-sec-btn"])
        .build();
    {
        let st_c = state.clone();
        cancel_btn.connect_clicked(move |_| st_c.close_sheet());
    }
    let save_btn = Button::builder()
        .label("Save")
        .css_classes(["flash-cal-primary-btn"])
        .build();
    {
        let st_c = state.clone();
        let edit_key = editing.map(|e| e.item_key.clone());
        let edit_cal = editing.map(|e| e.calendar_id).unwrap_or(0);
        let err_c = err_lbl.clone();
        save_btn.connect_clicked(move |_| {
            let title = title_e.text().trim().to_owned();
            if title.is_empty() {
                err_c.set_label("Enter an event title.");
                err_c.set_visible(true);
                return;
            }
            let (s, e) = notes_tv.buffer().bounds();
            let notes = notes_tv.buffer().text(&s, &e, true).to_string();
            let mut values = BTreeMap::new();
            values.insert("title".to_owned(), title);
            values.insert("start".to_owned(), to_rfc3339(&start_e.text(), offset_s));
            values.insert("end".to_owned(), to_rfc3339(&end_e.text(), offset_s));
            values.insert(
                "all_day".to_owned(),
                if all_day_val.get() { "true" } else { "false" }.to_owned(),
            );
            values.insert("location".to_owned(), loc_e.text().trim().to_owned());
            values.insert("notes".to_owned(), notes);
            let default_cal = if edit_cal != 0 {
                edit_cal
            } else {
                let srcs = st_c.sources.borrow();
                srcs.iter()
                    .find(|c| c.is_writable() && c.is_default())
                    .or_else(|| srcs.iter().find(|c| c.is_writable()))
                    .map(|c| c.calendar_id)
                    .unwrap_or(0)
            };
            if default_cal != 0 {
                values.insert("calendar".to_owned(), default_cal.to_string());
            }
            if let Err(msg) = st_c.submit_event_form(edit_key.as_deref(), &values) {
                err_c.set_label(&msg);
                err_c.set_visible(true);
                return;
            }
            st_c.close_sheet();
        });
    }
    btn_row.append(&cancel_btn);
    btn_row.append(&save_btn);
    sheet.append(&btn_row);

    let center = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .halign(Align::Center)
        .valign(Align::Center)
        .vexpand(true)
        .build();
    center.append(&sheet);
    scrim.append(&center);
    scrim
}

fn field_row(parent: &GtkBox, label: &str, value: &str, placeholder: &str) -> Entry {
    parent.append(
        &Label::builder()
            .label(label)
            .xalign(0.0)
            .css_classes(["flash-cal-field-label"])
            .build(),
    );
    let e = Entry::builder()
        .text(value)
        .placeholder_text(placeholder)
        .has_frame(false)
        .css_classes(["flash-cal-entry"])
        .build();
    parent.append(&e);
    e
}

fn to_rfc3339(raw: &str, offset_s: i64) -> String {
    let trimmed = raw.trim();
    if trimmed.contains('T') {
        return trimmed.to_owned();
    }
    let (d_str, t_str) = trimmed.split_once(' ').unwrap_or((trimmed, "09:00"));
    let sign = if offset_s < 0 { '-' } else { '+' };
    let abs = offset_s.unsigned_abs();
    let oh = abs / 3600;
    let om = (abs % 3600) / 60;
    format!("{d_str}T{t_str}:00{sign}{oh:02}:{om:02}")
}

fn icon_meta_row(icon: &str, text: &str, class: &str) -> GtkBox {
    let p = theme::current_palette();
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .valign(Align::Start)
        .build();
    let img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .margin_top(2)
        .build();
    if let Some(tex) = glyphs::glyph(icon, p.text_tertiary, 1.0, 12) {
        img.set_paintable(Some(&tex));
    }
    row.append(&img);
    row.append(
        &Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .css_classes([class])
            .build(),
    );
    row
}

fn hairline() -> GtkBox {
    GtkBox::builder()
        .hexpand(true)
        .height_request(1)
        .css_classes(["flash-cal-hairline"])
        .build()
}
