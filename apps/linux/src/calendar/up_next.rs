//! "Up Next" calendar tray popover mirroring `CalendarMenuBarPopoverView.swift`.
//!
//! StatusNotifierItem (`org.kde.StatusNotifierItem`) does not expose a native AppKit-style
//! anchored popover, so this opens a compact frameless layer-shell/top-level floating card
//! from the tray menu ("Up Next") or tray middle-click (`SecondaryActivate`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use flash_core::Core;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, Label, Orientation, PolicyType, ScrolledWindow,
    Separator, Window,
};

use super::decode::{self, CalEvent};
use super::model;
use crate::actions;
use crate::theme;

/// `CalendarMetrics.menuBarPopoverWidth` (320 pt).
const POPOVER_WIDTH: i32 = 320;
/// `CalendarMetrics.menuBarPopoverMaxListHeight` (220 pt).
const MAX_LIST_HEIGHT: i32 = 220;

thread_local! {
    static UP_NEXT_WIN: RefCell<Option<Window>> = const { RefCell::new(None) };
}

/// Returns today's `(up_next, remaining_today)` from `events` using `now_secs`.
pub fn partition_today_events(
    events: &[CalEvent],
    now_secs: i64,
) -> (Option<&CalEvent>, Vec<&CalEvent>) {
    let offset = model::local_utc_offset_secs();
    let (today, _) = model::unix_to_day_mins(now_secs, offset);
    let mut today_evs: Vec<&CalEvent> = events
        .iter()
        .filter(|e| !e.is_all_day() && e.end_s > now_secs)
        .filter(|e| {
            let (start_day, _) = model::unix_to_day_mins(e.start_s, offset);
            start_day == today || (e.start_s <= now_secs && e.end_s > now_secs)
        })
        .collect();
    today_evs.sort_by_key(|e| e.start_s);
    let up_next = today_evs.first().copied();
    let rest = if up_next.is_some() {
        today_evs.into_iter().skip(1).collect()
    } else {
        Vec::new()
    };
    (up_next, rest)
}

/// Compact one-line summary for the tray menu ("Up Next: Standup in 5 min").
pub fn menu_summary_line(core: &Core) -> Option<String> {
    let block = core.calendar_events().ok()?;
    let events = decode::decode_events(&block);
    let now = now_unix_secs();
    let (up_next, _) = partition_today_events(&events, now);
    let ev = up_next?;
    let title = if ev.title.is_empty() {
        "Meeting"
    } else {
        &ev.title
    };
    let badge = relative_badge(ev, now);
    Some(format!("Up Next: {title} ({badge})"))
}

/// Opens or toggles the compact Up Next popover window.
pub fn toggle(app: &Application, core: Arc<Core>) {
    let existing = UP_NEXT_WIN.with(|s| s.borrow().clone());
    if let Some(w) = existing {
        w.close();
        UP_NEXT_WIN.with(|s| *s.borrow_mut() = None);
        return;
    }

    let win = Window::builder()
        .application(app)
        .title("Up Next")
        .decorated(false)
        .resizable(false)
        .default_width(POPOVER_WIDTH)
        .css_classes(["flash-window", "flash-overlay-card"])
        .build();

    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10) // CalendarMetrics.spaceMedium
        .margin_start(14) // CalendarMetrics.spaceLarge
        .margin_end(14)
        .margin_top(14)
        .margin_bottom(14)
        .build();
    win.set_child(Some(&root));

    let content_slot = Rc::new(RefCell::new(root.clone()));
    let rebuild: Rc<dyn Fn()> = {
        let app_c = app.clone();
        let core_c = Arc::clone(&core);
        let slot = content_slot.clone();
        let w = win.clone();
        Rc::new(move || {
            let root = slot.borrow().clone();
            while let Some(c) = root.first_child() {
                root.remove(&c);
            }
            let now = now_unix_secs();
            let events = core_c
                .calendar_events()
                .ok()
                .map(|b| decode::decode_events(&b))
                .unwrap_or_default();
            let (up_next, rest) = partition_today_events(&events, now);
            let p = theme::current_palette();

            // Header row
            let header = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(6)
                .valign(Align::Center)
                .build();
            let (today, _) = model::unix_to_day_mins(now, model::local_utc_offset_secs());
            header.append(
                &Label::builder()
                    .label(format!("{} {}", today.month_name(), today.day))
                    .xalign(0.0)
                    .hexpand(true)
                    .css_classes(["flash-overlay-title"])
                    .build(),
            );
            let ref_btn = Button::builder()
                .label("\u{21BB}")
                .tooltip_text("Refresh Calendars")
                .css_classes(["flash-pill-btn"])
                .build();
            {
                let c = Arc::clone(&core_c);
                ref_btn.connect_clicked(move |_| {
                    let _ = c.calendar_refresh();
                });
            }
            let close_btn = Button::builder()
                .label("\u{2715}")
                .tooltip_text("Close")
                .css_classes(["flash-pill-btn"])
                .build();
            {
                let wc = w.clone();
                close_btn.connect_clicked(move |_| wc.close());
            }
            header.append(&ref_btn);
            header.append(&close_btn);
            root.append(&header);

            // Up Next hero card
            if let Some(ev) = up_next {
                let hero = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .spacing(6)
                    .css_classes(["flash-overlay-card"])
                    .build();
                let meta = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(6)
                    .build();
                let badge = Label::builder()
                    .label(relative_badge(ev, now))
                    .xalign(0.0)
                    .hexpand(true)
                    .css_classes(["flash-overlay-badge"])
                    .build();
                let range = Label::builder()
                    .label(short_time_range(ev))
                    .css_classes(["flash-overlay-hint"])
                    .build();
                meta.append(&badge);
                meta.append(&range);
                hero.append(&meta);

                let title_lbl = Label::builder()
                    .label(if ev.title.is_empty() {
                        "Meeting"
                    } else {
                        &ev.title
                    })
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["flash-overlay-title"])
                    .build();
                hero.append(&title_lbl);

                if !ev.location.is_empty() && ev.join_url.is_empty() {
                    hero.append(
                        &Label::builder()
                            .label(&ev.location)
                            .xalign(0.0)
                            .ellipsize(pango::EllipsizeMode::End)
                            .css_classes(["flash-overlay-hint"])
                            .build(),
                    );
                }

                if !ev.join_url.is_empty() {
                    let join_btn = Button::builder()
                        .label("Join Meeting")
                        .css_classes(["flash-pill-btn", "primary"])
                        .build();
                    let url = ev.join_url.clone();
                    let wc = w.clone();
                    join_btn.connect_clicked(move |_| {
                        let _ = actions::spawn_xdg_open_url(&url);
                        wc.close();
                    });
                    hero.append(&join_btn);
                }
                root.append(&hero);
            } else {
                root.append(
                    &Label::builder()
                        .label("No more meetings today.")
                        .xalign(0.0)
                        .css_classes(["flash-overlay-hint"])
                        .build(),
                );
            }

            if !rest.is_empty() {
                root.append(&Separator::new(Orientation::Horizontal));
                root.append(
                    &Label::builder()
                        .label("LATER TODAY")
                        .xalign(0.0)
                        .css_classes(["flash-overlay-eyebrow"])
                        .build(),
                );
                let list = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .spacing(4)
                    .build();
                for ev in rest {
                    let row = GtkBox::builder()
                        .orientation(Orientation::Horizontal)
                        .spacing(8)
                        .build();
                    let text_col = GtkBox::builder()
                        .orientation(Orientation::Vertical)
                        .spacing(1)
                        .hexpand(true)
                        .build();
                    text_col.append(
                        &Label::builder()
                            .label(if ev.title.is_empty() {
                                "(No title)"
                            } else {
                                &ev.title
                            })
                            .xalign(0.0)
                            .ellipsize(pango::EllipsizeMode::End)
                            .css_classes(["flash-info-val"])
                            .build(),
                    );
                    text_col.append(
                        &Label::builder()
                            .label(short_time_range(ev))
                            .xalign(0.0)
                            .css_classes(["flash-overlay-hint"])
                            .build(),
                    );
                    row.append(&text_col);
                    if !ev.join_url.is_empty() {
                        let jb = Button::builder()
                            .label("Join")
                            .css_classes(["flash-pill-btn"])
                            .build();
                        let url = ev.join_url.clone();
                        let wc = w.clone();
                        jb.connect_clicked(move |_| {
                            let _ = actions::spawn_xdg_open_url(&url);
                            wc.close();
                        });
                        row.append(&jb);
                    }
                    let _ = p.accent_fill;
                    list.append(&row);
                }
                let scroll = ScrolledWindow::builder()
                    .hscrollbar_policy(PolicyType::Never)
                    .vscrollbar_policy(PolicyType::Automatic)
                    .max_content_height(MAX_LIST_HEIGHT)
                    .propagate_natural_height(true)
                    .child(&list)
                    .build();
                root.append(&scroll);
            }

            root.append(&Separator::new(Orientation::Horizontal));
            let footer = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let open_cal = Button::builder()
                .label("Open Calendar")
                .css_classes(["flash-pill-btn"])
                .build();
            {
                let a = app_c.clone();
                let c = Arc::clone(&core_c);
                let wc = w.clone();
                open_cal.connect_clicked(move |_| {
                    wc.close();
                    let a2 = a.clone();
                    let c2 = Arc::clone(&c);
                    glib::idle_add_local_once(move || super::open(&a2, c2, ""));
                });
            }
            let open_sched = Button::builder()
                .label("My Schedule")
                .css_classes(["flash-pill-btn"])
                .build();
            {
                let wc = w.clone();
                open_sched.connect_clicked(move |_| {
                    wc.close();
                    crate::panel::with_app_state(|st| {
                        if !st.is_visible {
                            let _ = st.show(None);
                        }
                        st.enter_scope(crate::input::ActiveScope::Calendar, "");
                    });
                });
            }
            footer.append(&open_cal);
            footer.append(&GtkBox::builder().hexpand(true).build());
            footer.append(&open_sched);
            root.append(&footer);
        })
    };

    rebuild();
    win.connect_destroy(|_| {
        UP_NEXT_WIN.with(|s| *s.borrow_mut() = None);
    });
    win.present();
    UP_NEXT_WIN.with(|s| *s.borrow_mut() = Some(win));
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn relative_badge(ev: &CalEvent, now_secs: i64) -> String {
    if ev.start_s <= now_secs {
        "LIVE NOW".to_owned()
    } else {
        let mins = (ev.start_s - now_secs + 59) / 60;
        if mins < 60 {
            format!("IN {mins} MIN")
        } else {
            let hrs = mins / 60;
            format!("IN {hrs}H")
        }
    }
}

fn short_time_range(ev: &CalEvent) -> String {
    let offset = model::local_utc_offset_secs();
    format!(
        "{} \u{2013} {}",
        format_hhmm(ev.start_s, offset),
        format_hhmm(ev.end_s, offset)
    )
}

fn format_hhmm(unix_secs: i64, offset: i64) -> String {
    let (_, mins) = model::unix_to_day_mins(unix_secs, offset);
    let h = mins / 60;
    let m = mins % 60;
    format!("{h:02}:{m:02}")
}
