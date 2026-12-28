//! Settings > Calendar page matching `CalendarPage.swift` using only the shared Stitch kit.
//! Hides Google Calendar in local builds where no OAuth client id was compiled in.

use std::rc::Rc;

use flash_core::calendar::{
    ALLOWED_UPCOMING_MINUTES, CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN, CalendarAccountState,
    CalendarProvider,
};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Image, Label, Orientation, Widget};

use crate::calendar::decode::{self, CalAccount, CalSource};
use crate::calendar::glyphs;
use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::theme;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .build();
    let set_error = {
        let slot = error_slot.clone();
        Rc::new(move |msg: Option<String>| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some(m) = msg {
                slot.append(&kit::note_error(&m));
            }
        })
    };

    let enabled = ctx
        .core
        .setting_get("calendar.enabled")
        .is_ok_and(|v| v.trim() == "true");
    let upcoming = ctx
        .core
        .setting_get("calendar.upcoming_minutes")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(10);
    let accounts: Vec<CalAccount> = ctx
        .core
        .calendar_accounts()
        .map(|b| decode::decode_accounts(&b))
        .unwrap_or_default();
    let calendars: Vec<CalSource> = ctx
        .core
        .calendar_list(0)
        .map(|b| decode::decode_calendars(&b))
        .unwrap_or_default();

    // Section 1: Calendar controls
    let (sec, card) = kit::section("Calendar");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(enabled, move |on| {
            let res = ctx_c
                .core
                .setting_set("calendar.enabled", if on { "true" } else { "false" });
            err_c(
                res.err()
                    .map(|e| format!("Could not update Calendar setting: {e}")),
            );
            ctx_c.rebuild_current_page();
        });
        kit::card_row(&card, "Enable Calendar in Flash", None, false, &sw);
    }
    {
        let opts: Vec<(String, String)> = ALLOWED_UPCOMING_MINUTES
            .iter()
            .map(|&m| {
                let label = if m == 0 {
                    "Off".to_owned()
                } else {
                    format!("{m} minutes before")
                };
                (m.to_string(), label)
            })
            .collect();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &upcoming.to_string(), move |val| {
            let res = ctx_c.core.setting_set("calendar.upcoming_minutes", &val);
            err_c(
                res.err()
                    .map(|e| format!("Could not update Up Next window: {e}")),
            );
        });
        kit::card_row(&card, "Show in Up Next", None, false, &dd);
    }

    let writable: Vec<&CalSource> = calendars.iter().filter(|c| c.is_writable()).collect();
    if !writable.is_empty() {
        let default_id = writable
            .iter()
            .find(|c| c.is_default())
            .or_else(|| writable.first())
            .map(|c| c.calendar_id)
            .unwrap_or(0);
        let opts: Vec<(String, String)> = writable
            .iter()
            .map(|c| (c.calendar_id.to_string(), c.name.clone()))
            .collect();
        let cals_c = calendars.clone();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &default_id.to_string(), move |val| {
            if let Ok(cid) = val.parse::<u64>()
                && let Some(cal) = cals_c.iter().find(|c| c.calendar_id == cid)
            {
                let mut flags = CALENDAR_FLAG_DEFAULT;
                if cal.is_shown() {
                    flags |= CALENDAR_FLAG_SHOWN;
                }
                let res = ctx_c
                    .core
                    .calendar_set(cal.account_id, cal.calendar_id, flags);
                err_c(
                    res.err()
                        .map(|e| format!("Could not update default calendar: {e}")),
                );
            }
        });
        kit::card_row(&card, "New events go to", None, false, &dd);
    }

    let actions = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .build();
    {
        let ctx_c = ctx.clone();
        actions.append(&kit::button("Open Calendar Window", move || {
            let _ = ctx_c.core.setting_set("calendar.enabled", "true");
            if let Some(app) = ctx_c.window.application() {
                crate::calendar::open(&app, std::sync::Arc::clone(&ctx_c.core), "");
            }
        }));
    }
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        actions.append(&kit::button("Refresh Now", move || {
            let _ = ctx_c.core.setting_set("calendar.enabled", "true");
            let res = ctx_c.core.calendar_refresh();
            err_c(
                res.err()
                    .map(|e| format!("Could not refresh calendars: {e}")),
            );
        }));
    }
    kit::card_row(
        &card,
        "Schedule & Sync",
        Some(
            "Flash syncs calendars only when you open the launcher, My Schedule, or the Calendar window.",
        ),
        true,
        &actions,
    );
    stack.append(&sec);
    stack.append(&error_slot);

    // Section 2: Accounts (no Apple Calendar/Reminders/Contacts on Linux)
    let (acc_sec, acc_card) = kit::section("Accounts");
    if accounts.is_empty() {
        let note = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .css_classes(["flash-settings-row"])
            .build();
        let desc = if flash_core::calendar::google_oauth_available() {
            "Connect Google Calendar or iCloud CalDAV to see your schedule and join meetings."
        } else {
            "Connect iCloud CalDAV to see your schedule and join meetings. Google Calendar sign-in requires a release-build OAuth client ID."
        };
        note.append(
            &Label::builder()
                .label(desc)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["flash-settings-row-desc"])
                .build(),
        );
        acc_card.append(&note);
    } else {
        for acc in &accounts {
            if acc_card.first_child().is_some() {
                kit::add_divider(&acc_card);
            }
            let title = if acc.address.is_empty() {
                acc.provider.display_name()
            } else {
                acc.address.as_str()
            };
            let status = if !acc.status_line.is_empty() {
                acc.status_line.clone()
            } else {
                match acc.state {
                    CalendarAccountState::Connected => {
                        format!("{} \u{00B7} Connected", acc.provider.display_name())
                    }
                    CalendarAccountState::Authorizing => {
                        format!(
                            "{} \u{00B7} Finish sign-in in your browser\u{2026}",
                            acc.provider.display_name()
                        )
                    }
                    CalendarAccountState::Checking => {
                        format!(
                            "{} \u{00B7} Verifying credentials\u{2026}",
                            acc.provider.display_name()
                        )
                    }
                    CalendarAccountState::NeedsSignIn => {
                        format!("{} \u{00B7} Sign in again", acc.provider.display_name())
                    }
                    CalendarAccountState::NeedsPassword => {
                        format!(
                            "{} \u{00B7} App-specific password needed",
                            acc.provider.display_name()
                        )
                    }
                }
            };
            let row_btns = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            if acc.state == CalendarAccountState::NeedsSignIn
                && acc.provider == CalendarProvider::Google
                && flash_core::calendar::google_oauth_available()
            {
                let ctx_c = ctx.clone();
                let err_c = set_error.clone();
                row_btns.append(&kit::button("Sign In", move || {
                    let res = ctx_c
                        .core
                        .calendar_account_add(CalendarProvider::Google, None, None);
                    err_c(
                        res.err()
                            .map(|e| format!("Could not start Google Calendar sign-in: {e}")),
                    );
                    ctx_c.rebuild_current_page();
                }));
            } else if acc.state == CalendarAccountState::NeedsPassword {
                let ctx_c = ctx.clone();
                let prefill = acc.address.clone();
                row_btns.append(&kit::button("Update Password", move || {
                    show_icloud_sheet(&ctx_c, &prefill);
                }));
            }
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let id = acc.account_id;
            row_btns.append(&kit::danger_text_button("Remove", move || {
                let res = ctx_c.core.calendar_account_remove(id);
                err_c(res.err().map(|e| format!("Could not remove account: {e}")));
                ctx_c.rebuild_current_page();
            }));
            acc_card.append(&kit::row(title, Some(&status), false, &row_btns));
        }
    }

    kit::add_divider(&acc_card);
    let add_btns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    if flash_core::calendar::google_oauth_available() {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        add_btns.append(&kit::primary_button("Add Google Calendar", move || {
            let _ = ctx_c.core.setting_set("calendar.enabled", "true");
            let res = ctx_c
                .core
                .calendar_account_add(CalendarProvider::Google, None, None);
            err_c(
                res.err()
                    .map(|e| format!("Could not start Google Calendar sign-in: {e}")),
            );
            ctx_c.rebuild_current_page();
        }));
    }
    {
        let ctx_c = ctx.clone();
        add_btns.append(&kit::button("Add iCloud\u{2026}", move || {
            let _ = ctx_c.core.setting_set("calendar.enabled", "true");
            show_icloud_sheet(&ctx_c, "");
        }));
    }
    acc_card.append(&add_btns);
    stack.append(&acc_sec);

    // Per-account calendar visibility switches
    let p = theme::current_palette();
    for acc in &accounts {
        let items: Vec<&CalSource> = calendars
            .iter()
            .filter(|c| c.account_id == acc.account_id)
            .collect();
        if items.is_empty() {
            continue;
        }
        let heading = if acc.address.is_empty() {
            acc.provider.display_name()
        } else {
            acc.address.as_str()
        };
        let (c_sec, c_card) = kit::section(heading);
        for cal in items {
            if c_card.first_child().is_some() {
                kit::add_divider(&c_card);
            }
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::SHEET_SPACING as i32)
                .valign(Align::Center)
                .css_classes(["flash-settings-row", "compact"])
                .build();
            let hex = cal.color_hex.trim().trim_start_matches('#');
            let rgb = u32::from_str_radix(hex, 16).unwrap_or(p.accent_fill);
            let dot = Image::builder()
                .pixel_size(css::ROW_ICON_BOX / 3)
                .width_request(css::ROW_ICON_BOX / 3)
                .height_request(css::ROW_ICON_BOX / 3)
                .build();
            if let Some(tex) = glyphs::dot(rgb, css::ROW_ICON_BOX / 3) {
                dot.set_paintable(Some(&tex));
            }
            row.append(&dot);
            row.append(
                &Label::builder()
                    .label(&cal.name)
                    .xalign(0.0)
                    .hexpand(true)
                    .css_classes(["flash-settings-row-title"])
                    .build(),
            );
            let ctx_c = ctx.clone();
            let cal_c = cal.clone();
            let sw = kit::switch(cal.is_shown(), move |shown| {
                let mut flags = if shown { CALENDAR_FLAG_SHOWN } else { 0 };
                if cal_c.is_default() {
                    flags |= CALENDAR_FLAG_DEFAULT;
                }
                let _ = ctx_c
                    .core
                    .calendar_set(cal_c.account_id, cal_c.calendar_id, flags);
            });
            row.append(&sw);
            c_card.append(&row);
        }
        stack.append(&c_sec);
    }

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn show_icloud_sheet(ctx: &Rc<SettingsContext>, prefill_email: &str) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(
        &Label::builder()
            .label("Create an app-specific password at account.apple.com. Flash stores it only in your system keyring (org.freedesktop.secrets).")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["flash-settings-row-desc"])
            .build(),
    );
    let email_e = kit::entry("Apple Account email", prefill_email, 0);
    let pass_e = kit::entry("App-specific password", "", 0);
    pass_e.set_visibility(false);
    pass_e.set_input_purpose(gtk4::InputPurpose::Password);
    body.append(&email_e);
    body.append(&pass_e);

    let err_lbl = kit::note_error("");
    err_lbl.set_visible(false);
    body.append(&err_lbl);

    let btns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    {
        let ctx_c = ctx.clone();
        btns.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));
    }
    {
        let ctx_c = ctx.clone();
        let err_c = err_lbl.clone();
        btns.append(&kit::primary_button("Connect", move || {
            let email = email_e.text().trim().to_owned();
            let password = pass_e.text().to_string();
            pass_e.set_text("");
            if email.is_empty() || !email.contains('@') || password.is_empty() {
                err_c.set_label("Enter your Apple Account email and app-specific password.");
                err_c.set_visible(true);
                return;
            }
            match ctx_c.core.calendar_account_add(
                CalendarProvider::Icloud,
                Some(&email),
                Some(&password),
            ) {
                Ok(()) => {
                    ctx_c.sheets.dismiss();
                    ctx_c.rebuild_current_page();
                }
                Err(e) => {
                    err_c.set_label(&format!("Could not connect iCloud account: {e}"));
                    err_c.set_visible(true);
                }
            }
        }));
    }
    body.append(&btns);
    ctx.sheets.show("Connect iCloud Calendar", &body);
}
