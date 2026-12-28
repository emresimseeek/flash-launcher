//! Day / 5 Days / Week scrollable time grid drawn with exact `CalendarChrome.swift` metrics.

use std::rc::Rc;

use gtk4::cairo::{Context, LineCap};
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, DrawingArea, Fixed, GestureClick, Image, Label, Orientation, PolicyType,
    ScrolledWindow,
};

use crate::calendar::CalendarState;
use crate::calendar::css;
use crate::calendar::decode::CalEvent;
use crate::calendar::glyphs;
use crate::calendar::model::{self, CalendarViewMode, DayDate};
use crate::icons::rounded_path;
use crate::theme;

const HOURS_PER_DAY: i32 = 24;
const TOTAL_GRID_HEIGHT: i32 = (HOURS_PER_DAY as f64 * css::HOUR_HEIGHT) as i32;
/// `CalendarChrome.swift`: `cardInsetX` (2 pt), `cardBarWidth` (3 pt), `cardBarInset` (2 pt),
/// `cardRadius` (5 pt), `cardTextLeading` (8 pt), `cardTextTrailing` (4 pt), `cardTextTop` (2 pt).
const CARD_INSET_X: f64 = 2.0;
const CARD_BAR_W: f64 = 3.0;
const CARD_BAR_INSET: f64 = 2.0;
const CARD_RADIUS: f64 = 5.0;
const CARD_TEXT_LEAD: i32 = 8;
const CARD_TEXT_TRAIL: i32 = 3;
const CARD_TEXT_TOP: i32 = 2;
/// `CalendarChrome.swift`: `nowLineWidth` (1.5 pt), `nowDotDiameter` (8 pt), `nowPillHeight` (17 pt), `nowPillRadius` (5 pt).
const NOW_LINE_W: f64 = 1.5;
const NOW_DOT_R: f64 = 4.0;
const NOW_PILL_H: f64 = css::NOW_PILL_HEIGHT;
const NOW_PILL_R: f64 = css::NOW_PILL_RADIUS;
/// `CalendarChrome.swift`: `scrollAnchorClearance` (12 pt) above 08:00.
const SCROLL_ANCHOR_Y: f64 = 8.0 * css::HOUR_HEIGHT - 12.0;

pub fn build_grid_area(state: &Rc<CalendarState>, grid_width: i32) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();

    let p = theme::current_palette();
    let (today, now_mins) = state.effective_now();
    let offset_s = model::local_utc_offset_secs();
    let anchor = state.anchor_date.get();
    let mode = state.view_mode.get();
    let days = model::visible_days(anchor, mode);
    let col_count = days.len().max(1);
    let usable_w = (grid_width - css::TIME_COL_WIDTH).max(200);
    let col_w = usable_w as f64 / col_count as f64;

    // Day header row
    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .css_classes(["flash-cal-day-header"])
        .build();
    let tz_lbl = Label::builder()
        .label(model::format_tz_label(offset_s))
        .width_request(css::TIME_COL_WIDTH)
        .halign(Align::Center)
        .valign(Align::Center)
        .css_classes(["flash-cal-tz-label"])
        .build();
    header.append(&tz_lbl);

    let cols_box = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .homogeneous(true)
        .hexpand(true)
        .build();
    for &day in &days {
        let is_today = day == today;
        let cell = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(5)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        cell.append(
            &Label::builder()
                .label(day.weekday_short())
                .css_classes(["flash-cal-day-name"])
                .build(),
        );
        cell.append(
            &Label::builder()
                .label(day.day.to_string())
                .valign(Align::Center)
                .css_classes(if is_today {
                    vec!["flash-cal-day-num", "today"]
                } else {
                    vec!["flash-cal-day-num"]
                })
                .build(),
        );
        cols_box.append(&cell);
    }
    header.append(&cols_box);
    wrap.append(&header);

    // Optional all-day row
    let visible_events = state.visible_filtered_events();
    let visible_refs: Vec<&CalEvent> = visible_events.iter().collect();
    let all_day_events: Vec<&CalEvent> = visible_refs
        .iter()
        .copied()
        .filter(|e| e.is_all_day() && event_touches_days(e, &days))
        .collect();
    if !all_day_events.is_empty() {
        let ad_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .css_classes(["flash-cal-allday-row"])
            .build();
        ad_row.append(
            &Label::builder()
                .label("All day")
                .width_request(css::TIME_COL_WIDTH)
                .halign(Align::Center)
                .valign(Align::Center)
                .css_classes(["flash-cal-tz-label"])
                .build(),
        );
        let chips = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(4)
            .margin_start(4)
            .margin_end(4)
            .valign(Align::Center)
            .hexpand(true)
            .build();
        for ev in all_day_events.iter().take(6) {
            let chip = gtk4::Button::builder()
                .label(&ev.title)
                .css_classes(["flash-cal-mode-btn", "active"])
                .build();
            let st_c = state.clone();
            let key = ev.item_key.clone();
            chip.connect_clicked(move |_| {
                st_c.select_event(&key);
            });
            chips.append(&chip);
        }
        ad_row.append(&chips);
        wrap.append(&ad_row);
    }

    wrap.append(
        &GtkBox::builder()
            .hexpand(true)
            .height_request(1)
            .css_classes(["flash-cal-hairline"])
            .build(),
    );

    // Scrollable time grid (Cairo backdrop + positioned event card widgets inside Fixed)
    let fixed = Fixed::builder()
        .width_request(grid_width)
        .height_request(TOTAL_GRID_HEIGHT)
        .build();

    let bg = DrawingArea::builder()
        .content_width(grid_width)
        .content_height(TOTAL_GRID_HEIGHT)
        .build();
    let days_bg = days.clone();
    let sel_bg = state.selected_key.borrow().clone();
    let dark = p.dark;
    let text_rgb = p.text_primary;
    let tertiary_rgb = p.text_tertiary;
    let accent_rgb = p.accent_fill;
    let has_now_day = days.contains(&today);

    // Precompute positioned cards so Cairo draws exact card shells and GTK overlays sharp text.
    struct CardDraw {
        key: String,
        title: String,
        time_label: String,
        location: String,
        has_join: bool,
        color_rgb: u32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        selected: bool,
        cascaded: bool,
    }
    let mut cards: Vec<CardDraw> = Vec::new();
    for (col_idx, &day) in days.iter().enumerate() {
        let laid = model::layout_day_events(&visible_refs, day, offset_s);
        let col_x = css::TIME_COL_WIDTH as f64 + col_idx as f64 * col_w;
        for pe in laid {
            let x = col_x + pe.x_frac * col_w + CARD_INSET_X;
            let w = (pe.w_frac * col_w - CARD_INSET_X * 2.0).max(24.0);
            let y = pe.start_min / 60.0 * css::HOUR_HEIGHT;
            let h = ((pe.end_min - pe.start_min) / 60.0 * css::HOUR_HEIGHT)
                .max(crate::tokens::calendar::MIN_EVENT_HEIGHT);
            let (_, sm) = model::unix_to_day_mins(pe.event.start_s, offset_s);
            let (_, em) = model::unix_to_day_mins(pe.event.end_s, offset_s);
            let time_label = if h < 32.0 {
                model::format_hm(sm)
            } else {
                format!("{} \u{2013} {}", model::format_hm(sm), model::format_hm(em))
            };
            cards.push(CardDraw {
                key: pe.event.item_key.clone(),
                title: if pe.event.title.is_empty() {
                    "(No title)".to_owned()
                } else {
                    pe.event.title.clone()
                },
                time_label,
                location: pe.event.location.clone(),
                has_join: pe.event.has_join_url(),
                color_rgb: pe.event.color_rgb(accent_rgb),
                x,
                y,
                w,
                h,
                selected: sel_bg.as_deref() == Some(pe.event.item_key.as_str()),
                cascaded: pe.cascaded,
            });
        }
    }

    let bg_cards: Vec<(f64, f64, f64, f64, u32, bool, bool)> = cards
        .iter()
        .map(|c| (c.x, c.y, c.w, c.h, c.color_rgb, c.selected, c.cascaded))
        .collect();
    let bg_window_rgb = p.bg_window;
    bg.set_draw_func(move |_, cr, width, height| {
        let w = width as f64;
        let h = height as f64;
        let gx = css::TIME_COL_WIDTH as f64;
        let cw = (w - gx) / days_bg.len().max(1) as f64;

        // Column tints (today & weekend)
        for (idx, &day) in days_bg.iter().enumerate() {
            let cx = gx + idx as f64 * cw;
            if day == today {
                set_rgb(cr, accent_rgb, if dark { 0.035 } else { 0.025 });
                cr.rectangle(cx, 0.0, cw, h);
                let _ = cr.fill();
            } else if day.is_weekend() {
                set_rgb(cr, text_rgb, if dark { 0.018 } else { 0.022 });
                cr.rectangle(cx, 0.0, cw, h);
                let _ = cr.fill();
            }
        }

        // Hour and half-hour lines
        cr.set_line_width(1.0);
        for hour in 0..HOURS_PER_DAY {
            let y = hour as f64 * css::HOUR_HEIGHT + 0.5;
            set_rgb(cr, text_rgb, if dark { 0.075 } else { 0.085 });
            cr.move_to(gx, y);
            cr.line_to(w, y);
            let _ = cr.stroke();

            // Half-hour hairline
            let hy = y + css::HOUR_HEIGHT / 2.0;
            set_rgb(cr, text_rgb, (if dark { 0.075 } else { 0.085 }) * 0.32);
            cr.move_to(gx, hy);
            cr.line_to(w, hy);
            let _ = cr.stroke();

            // Hour label (skip if too close to current-time pill)
            let too_close = has_now_day && ((hour * 60) as i64 - now_mins).abs() < 14;
            if hour > 0 && !too_close {
                set_rgb(cr, tertiary_rgb, 1.0);
                cr.select_font_face(
                    "Inter",
                    gtk4::cairo::FontSlant::Normal,
                    gtk4::cairo::FontWeight::Normal,
                );
                cr.set_font_size(10.0);
                let txt = format!("{hour:02}:00");
                cr.move_to(8.0, y + 3.5);
                let _ = cr.show_text(&txt);
            }
        }

        // Vertical day dividers
        set_rgb(cr, text_rgb, if dark { 0.075 } else { 0.085 });
        for idx in 0..days_bg.len() {
            let cx = gx + idx as f64 * cw + 0.5;
            cr.move_to(cx, 0.0);
            cr.line_to(cx, h);
            let _ = cr.stroke();
        }

        // Event card backgrounds, borders, and inset color bars (non-cascaded only; cascaded cards
        // draw their own opaque mask inside Fixed so earlier card labels never bleed through).
        for &(x, y, card_w, card_h, rgb, selected, cascaded) in &bg_cards {
            if cascaded {
                continue;
            }
            rounded_path(cr, x, y, card_w, card_h, CARD_RADIUS);
            let fill_a = if dark { 0.19 } else { 0.16 } + if selected { 0.13 } else { 0.0 };
            set_rgb(cr, rgb, fill_a);
            let _ = cr.fill_preserve();
            set_rgb(cr, rgb, if selected { 0.78 } else { 0.28 });
            cr.set_line_width(if selected { 1.5 } else { 1.0 });
            let _ = cr.stroke();

            // Left saturated bar
            let bar_h = (card_h - CARD_BAR_INSET * 2.0).max(6.0);
            rounded_path(
                cr,
                x + CARD_BAR_INSET,
                y + CARD_BAR_INSET,
                CARD_BAR_W,
                bar_h,
                CARD_BAR_W / 2.0,
            );
            set_rgb(cr, rgb, 1.0);
            let _ = cr.fill();
        }

        // Current-time indicator (pill in gutter + dot + line across today's column)
        if let Some(today_idx) = days_bg.iter().position(|&d| d == today) {
            let ny = now_mins as f64 / 60.0 * css::HOUR_HEIGHT;
            let cx = gx + today_idx as f64 * cw;

            // Gutter pill
            rounded_path(
                cr,
                6.0,
                ny - NOW_PILL_H / 2.0,
                (css::TIME_COL_WIDTH as f64) - 12.0,
                NOW_PILL_H,
                NOW_PILL_R,
            );
            set_rgb(cr, css::NOW_ACCENT_RGB, 1.0);
            let _ = cr.fill();

            set_rgb(cr, 0xFFFFFF, 1.0);
            cr.select_font_face(
                "Inter",
                gtk4::cairo::FontSlant::Normal,
                gtk4::cairo::FontWeight::Bold,
            );
            cr.set_font_size(9.5);
            let label = model::format_hm(now_mins);
            cr.move_to(11.0, ny + 3.5);
            let _ = cr.show_text(&label);

            // Dot and line
            set_rgb(cr, css::NOW_ACCENT_RGB, 1.0);
            cr.arc(cx, ny, NOW_DOT_R, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_line_width(NOW_LINE_W);
            cr.set_line_cap(LineCap::Round);
            cr.move_to(cx + NOW_DOT_R, ny);
            cr.line_to(cx + cw, ny);
            let _ = cr.stroke();
        }
    });
    fixed.put(&bg, 0.0, 0.0);

    // Interactive label overlays for each event card (crisp Pango text + click-to-inspect).
    // Cascaded cards place an opaque mask DrawingArea right before their label box so they sit
    // strictly above the earlier card's GTK label widgets.
    for c in cards {
        if c.cascaded {
            let mask_w = c.w.floor() as i32;
            let mask_h = c.h.floor() as i32;
            let rgb = c.color_rgb;
            let sel = c.selected;
            let mask = DrawingArea::builder()
                .content_width(mask_w)
                .content_height(mask_h)
                .build();
            mask.set_draw_func(move |_, cr, width, height| {
                let cw = width as f64;
                let ch = height as f64;
                rounded_path(cr, 0.0, 0.0, cw, ch, CARD_RADIUS);
                set_rgb(cr, bg_window_rgb, 1.0);
                let _ = cr.fill();
                rounded_path(cr, 0.0, 0.0, cw, ch, CARD_RADIUS);
                let fill_a = if dark { 0.19 } else { 0.16 } + if sel { 0.13 } else { 0.0 };
                set_rgb(cr, rgb, fill_a);
                let _ = cr.fill_preserve();
                set_rgb(cr, rgb, if sel { 0.78 } else { 0.28 });
                cr.set_line_width(if sel { 1.5 } else { 1.0 });
                let _ = cr.stroke();
                let bar_h = (ch - CARD_BAR_INSET * 2.0).max(6.0);
                rounded_path(
                    cr,
                    CARD_BAR_INSET,
                    CARD_BAR_INSET,
                    CARD_BAR_W,
                    bar_h,
                    CARD_BAR_W / 2.0,
                );
                set_rgb(cr, rgb, 1.0);
                let _ = cr.fill();
            });
            fixed.put(&mask, c.x, c.y);
        }
        let ink = mix_rgb(c.color_rgb, text_rgb, if dark { 0.42 } else { 0.38 });
        let card_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(1)
            .width_request(c.w.floor() as i32)
            .height_request(c.h.floor() as i32)
            .margin_start(0)
            .overflow(gtk4::Overflow::Hidden)
            .build();
        let inner = GtkBox::builder()
            .orientation(if c.h < 32.0 {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            })
            .spacing(if c.h < 32.0 { 4 } else { 1 })
            .margin_start(CARD_TEXT_LEAD)
            .margin_end(CARD_TEXT_TRAIL)
            .margin_top(CARD_TEXT_TOP)
            .build();

        let title_lbl = Label::builder()
            .label(&c.title)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        let title_attrs = pango::AttrList::new();
        title_attrs.insert(pango::AttrInt::new_weight(pango::Weight::Semibold));
        title_attrs.insert(pango::AttrSize::new(10 * pango::SCALE));
        title_attrs.insert(pango::AttrColor::new_foreground(
            ((ink >> 16) as u16 & 0xFF) * 257,
            ((ink >> 8) as u16 & 0xFF) * 257,
            (ink as u16 & 0xFF) * 257,
        ));
        title_lbl.set_attributes(Some(&title_attrs));
        inner.append(&title_lbl);

        let show_meta = !(c.h < 32.0 && c.w < 120.0);
        let meta_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(4)
            .valign(Align::Center)
            .build();
        let time_lbl = Label::builder()
            .label(&c.time_label)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        let t_attrs = pango::AttrList::new();
        t_attrs.insert(pango::AttrSize::new(9 * pango::SCALE));
        t_attrs.insert(pango::AttrColor::new_foreground(
            ((ink >> 16) as u16 & 0xFF) * 257,
            ((ink >> 8) as u16 & 0xFF) * 257,
            (ink as u16 & 0xFF) * 257,
        ));
        time_lbl.set_attributes(Some(&t_attrs));
        time_lbl.set_opacity(0.76);
        meta_row.append(&time_lbl);

        if c.has_join && c.w >= 115.0 {
            let v_img = Image::builder()
                .pixel_size(10)
                .width_request(10)
                .height_request(10)
                .opacity(0.76)
                .build();
            if let Some(tex) = glyphs::glyph("video", ink, 1.0, 10) {
                v_img.set_paintable(Some(&tex));
            }
            meta_row.append(&v_img);
        }
        if show_meta {
            inner.append(&meta_row);
        }

        if c.h >= 76.0 && !c.location.is_empty() {
            let loc_lbl = Label::builder()
                .label(&c.location)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .build();
            let l_attrs = pango::AttrList::new();
            l_attrs.insert(pango::AttrSize::new(10 * pango::SCALE));
            l_attrs.insert(pango::AttrColor::new_foreground(
                ((ink >> 16) as u16 & 0xFF) * 257,
                ((ink >> 8) as u16 & 0xFF) * 257,
                (ink as u16 & 0xFF) * 257,
            ));
            loc_lbl.set_attributes(Some(&l_attrs));
            loc_lbl.set_opacity(0.66);
            inner.append(&loc_lbl);
        }
        card_box.append(&inner);

        let click = GestureClick::new();
        let st_c = state.clone();
        let key = c.key;
        click.connect_pressed(move |g, _, _, _| {
            g.set_state(gtk4::EventSequenceState::Claimed);
            st_c.select_event(&key);
        });
        card_box.add_controller(click);
        fixed.put(&card_box, c.x, c.y);
    }

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .overlay_scrolling(true)
        .vexpand(true)
        .hexpand(true)
        .css_classes(["flash-cal-scroll"])
        .child(&fixed)
        .build();
    let vadj = scroll.vadjustment();
    scroll.connect_map(move |_| {
        let adj = vadj.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
            adj.set_value(SCROLL_ANCHOR_Y);
        });
    });
    wrap.append(&scroll);
    let _ = CalendarViewMode::Week;
    wrap
}

fn event_touches_days(ev: &CalEvent, days: &[DayDate]) -> bool {
    let Some(first) = days.first().map(|d| d.iso()) else {
        return false;
    };
    let Some(last) = days.last().map(|d| d.iso()) else {
        return false;
    };
    if !ev.start_date.is_empty() && !ev.end_date.is_empty() {
        return ev.start_date <= last && ev.end_date >= first;
    }
    false
}

fn set_rgb(cr: &Context, rgb: u32, alpha: f64) {
    let r = ((rgb >> 16) & 0xFF) as f64 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f64 / 255.0;
    let b = (rgb & 0xFF) as f64 / 255.0;
    cr.set_source_rgba(r, g, b, alpha);
}

fn mix_rgb(a: u32, b: u32, t: f64) -> u32 {
    let ch = |shift: u32| {
        let va = ((a >> shift) & 0xFF) as f64;
        let vb = ((b >> shift) & 0xFF) as f64;
        ((va * (1.0 - t) + vb * t).round().clamp(0.0, 255.0)) as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
