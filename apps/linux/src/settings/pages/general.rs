//! General page matching `StitchGeneralTab` in `StitchSettingsTabs.swift`.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Image, Label, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::autostart;
use crate::settings::css;
use crate::settings::icons;
use crate::settings::kit;
use crate::theme;

const POP_TO_ROOT_CHOICES: &[i64] = &[0, 5, 10, 30, 60, 120, 180];
const MAX_SUGGESTIONS: i64 = 12;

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

    // Card 1: Hotkey, Launch at Login, Show On, Escape Key
    let core_card = kit::card();
    {
        let launcher_combo = ctx.store.get_string("commands.launcher_hotkey");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let rec = kit::recorder_pill(Some(&launcher_combo), false, move |next| {
            if let Some(combo) = next {
                if let Some(conflict) = crate::hotkeys::check_live_conflict(&combo) {
                    err_c(Some(conflict));
                    return;
                }
                err_c(
                    ctx_c
                        .store
                        .set_string("commands.launcher_hotkey", &combo)
                        .err(),
                );
            }
        });
        let desc = match crate::hotkeys::current_status() {
            crate::hotkeys::HotkeyStatus::PortalUnavailable => {
                crate::hotkeys::PORTAL_UNAVAILABLE_MSG
            }
            _ => "Keyboard shortcut to open Flash anywhere",
        };
        kit::card_row(&core_card, "Flash Hotkey", Some(desc), false, &rec);
        if let Some(conflict) = crate::hotkeys::conflict_for("commands.launcher_hotkey") {
            set_error(Some(conflict));
        }
    }

    {
        let login_on = autostart::is_enabled();
        let err_c = set_error.clone();
        let sw = kit::switch(login_on, move |on| {
            err_c(autostart::set_enabled(on).err());
        });
        kit::card_row(
            &core_card,
            "Launch at Login",
            Some("Open Flash automatically when you log in"),
            false,
            &sw,
        );
    }

    {
        let data_dir = ctx.core.data_dir().to_path_buf();
        let tray_on = crate::tray::is_enabled_in(&data_dir);
        let err_c = set_error.clone();
        let sw = kit::switch(tray_on, move |on| {
            err_c(crate::tray::set_enabled(&data_dir, on).err());
        });
        kit::card_row(
            &core_card,
            "Show Tray Icon",
            Some("Keep Flash accessible in the system tray"),
            false,
            &sw,
        );
    }

    {
        let show_on = ctx.store.get_string("launcher.show_on");
        let opts = vec![
            ("mouse".to_owned(), "Mouse Screen".to_owned()),
            ("active_window".to_owned(), "Active Window".to_owned()),
            ("primary".to_owned(), "Primary Screen".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &show_on, move |val| {
            err_c(ctx_c.store.set_string("launcher.show_on", &val).err());
        });
        kit::card_row(
            &core_card,
            "Show On",
            Some("Which screen Flash opens on"),
            false,
            &dd,
        );
    }

    {
        let esc = ctx.store.get_string("launcher.escape_behavior");
        let opts = vec![
            ("back".to_owned(), "Navigate back or close".to_owned()),
            ("close".to_owned(), "Close window".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &esc, move |val| {
            err_c(
                ctx_c
                    .store
                    .set_string("launcher.escape_behavior", &val)
                    .err(),
            );
        });
        kit::card_row(
            &core_card,
            "Escape Key",
            Some("What Esc does inside a command or list"),
            false,
            &dd,
        );
    }
    stack.append(&core_card);

    // Card 2: Window Mode, Window Size
    let win_card = kit::card();
    {
        let mode = ctx.store.get_string("ui.window_mode");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let seg = kit::segmented_control(
            &[("expanded", "Default"), ("compact", "Compact")],
            &mode,
            move |val| {
                err_c(ctx_c.store.set_string("ui.window_mode", &val).err());
            },
        );
        kit::card_row(
            &win_card,
            "Window Mode",
            Some("Start with a compact search bar or the full list"),
            false,
            &seg,
        );
    }

    {
        let size = ctx.store.get_string("ui.window_size");
        let opts = vec![
            ("compact".to_owned(), "Compact".to_owned()),
            ("default".to_owned(), "Default".to_owned()),
            ("large".to_owned(), "Large".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &size, move |val| {
            err_c(ctx_c.store.set_string("ui.window_size", &val).err());
        });
        kit::card_row(
            &win_card,
            "Window Size",
            Some("Panel width and visible rows"),
            false,
            &dd,
        );
    }
    stack.append(&win_card);

    // Appearance section (`StitchGeneralTab` lines 134-166)
    let (appearance_sec, appearance_card) = kit::section("Appearance");
    {
        let (theme_choice, _, sys_dark) = theme::current_choice();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let picker = kit::theme_dropdown(theme_choice, sys_dark, move |next| {
            if let Err(e) = ctx_c.store.set_string("ui.theme", next.as_setting()) {
                err_c(Some(e));
                return;
            }
            err_c(None);
            let (_, acc, sd) = theme::current_choice();
            ctx_c.apply_theme(next, acc, sd);
            ctx_c.rebuild_current_page();
        });
        kit::card_row(
            &appearance_card,
            "Theme",
            Some("Colours of the launcher and every Flash window"),
            false,
            &picker,
        );
    }

    {
        let (_, accent_choice, _) = theme::current_choice();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dots = kit::accent_dots(accent_choice, move |next| {
            if let Err(e) = ctx_c.store.set_string("ui.accent", next.as_setting()) {
                err_c(Some(e));
                return;
            }
            err_c(None);
            let (th, _, sd) = theme::current_choice();
            ctx_c.apply_theme(th, next, sd);
        });
        kit::card_row(
            &appearance_card,
            "Accent Color",
            Some("Switches, selection marks and links"),
            false,
            &dots,
        );
    }

    {
        let skin = ctx.store.get_string("emoji.skin_tone");
        let opts = vec![
            ("default".to_owned(), "\u{1F44B}  Default".to_owned()),
            ("light".to_owned(), "\u{1F44B}\u{1F3FB}  Light".to_owned()),
            (
                "medium_light".to_owned(),
                "\u{1F44B}\u{1F3FC}  Medium Light".to_owned(),
            ),
            ("medium".to_owned(), "\u{1F44B}\u{1F3FD}  Medium".to_owned()),
            (
                "medium_dark".to_owned(),
                "\u{1F44B}\u{1F3FE}  Medium Dark".to_owned(),
            ),
            ("dark".to_owned(), "\u{1F44B}\u{1F3FF}  Dark".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &skin, move |val| {
            err_c(ctx_c.store.set_string("emoji.skin_tone", &val).err());
        });
        kit::card_row(
            &appearance_card,
            "Emoji Skin Tone",
            Some("Default tone in the emoji picker"),
            false,
            &dd,
        );
    }
    stack.append(&appearance_sec);

    // Card 4: Suggestions, Hidden Suggestions, Keep Search Open
    let sugg_card = kit::card();
    let shows_suggestions = ctx.store.get_bool("ui.suggestions");
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(shows_suggestions, move |on| {
            if let Err(e) = ctx_c.store.set_bool("ui.suggestions", on) {
                err_c(Some(e));
                return;
            }
            err_c(None);
            ctx_c.rebuild_current_page();
        });
        kit::card_row(
            &sugg_card,
            "Show Suggestions",
            Some("Recent & frequent items in the empty window"),
            false,
            &sw,
        );
    }

    if shows_suggestions {
        let count = ctx.store.get_int("ui.suggestion_count");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let step = kit::stepper_row(count, 1, MAX_SUGGESTIONS, move |val| {
            err_c(ctx_c.store.set_int("ui.suggestion_count", val).err());
        });
        kit::card_row(
            &sugg_card,
            "Number of Suggestions",
            Some("Rows shown before you type"),
            true,
            &step,
        );
    }

    {
        let has_hidden = !ctx.store.get_string_list("home.hidden").is_empty();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let btn = kit::button("Reset", move || match ctx_c.core.suggestion_unhide_all() {
            Ok(()) => {
                err_c(None);
                ctx_c.rebuild_current_page();
            }
            Err(e) => err_c(Some(e.to_string())),
        });
        btn.set_sensitive(has_hidden);
        kit::card_row(
            &sugg_card,
            "Hidden Suggestions",
            Some("Bring back items you removed from the empty window"),
            true,
            &btn,
        );
    }

    {
        let secs = ctx.store.get_int("launcher.pop_to_root_seconds");
        let opts: Vec<(String, String)> = POP_TO_ROOT_CHOICES
            .iter()
            .map(|&s| {
                let label = if s == 0 {
                    "Immediately".to_owned()
                } else {
                    format!("{s} seconds")
                };
                (s.to_string(), label)
            })
            .collect();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &secs.to_string(), move |val| {
            if let Ok(n) = val.parse::<i64>() {
                err_c(ctx_c.store.set_int("launcher.pop_to_root_seconds", n).err());
            }
        });
        kit::card_row(
            &sugg_card,
            "Keep Search Open",
            Some("Remember query briefly after hiding"),
            false,
            &dd,
        );
    }
    stack.append(&sugg_card);

    // Pinned section (shown only when non-empty, matching `StitchGeneralTab`).
    let pins = ctx.core.pins().unwrap_or_default();
    if !pins.is_empty() {
        let (pins_sec, pins_card) = kit::section("Pinned");
        let palette = theme::current_palette();
        let titles = ctx.item_titles();
        for (idx, key) in pins.iter().enumerate() {
            if idx > 0 {
                kit::add_divider(&pins_card);
            }
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .valign(Align::Center)
                .css_classes(["flash-settings-row", "compact"])
                .build();
            let title = titles.get(key).cloned().unwrap_or_else(|| key.to_owned());
            row.append(
                &Label::builder()
                    .label(&title)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-settings-row-title"])
                    .build(),
            );
            let up = pin_glyph_btn("chevron-up", "Move Up", palette.text_secondary);
            up.set_sensitive(idx > 0);
            {
                let ctx_c = ctx.clone();
                let key_c = key.clone();
                let err_c = set_error.clone();
                up.connect_clicked(
                    move |_| match ctx_c.core.pin_set(&key_c, (idx - 1) as u32) {
                        Ok(()) => {
                            err_c(None);
                            ctx_c.rebuild_current_page();
                        }
                        Err(e) => err_c(Some(e.to_string())),
                    },
                );
            }
            let down = pin_glyph_btn("chevron-down", "Move Down", palette.text_secondary);
            down.set_sensitive(idx + 1 < pins.len());
            {
                let ctx_c = ctx.clone();
                let key_c = key.clone();
                let err_c = set_error.clone();
                down.connect_clicked(
                    move |_| match ctx_c.core.pin_set(&key_c, (idx + 1) as u32) {
                        Ok(()) => {
                            err_c(None);
                            ctx_c.rebuild_current_page();
                        }
                        Err(e) => err_c(Some(e.to_string())),
                    },
                );
            }
            let rm = pin_glyph_btn("minus-circle", "Remove", palette.text_secondary);
            {
                let ctx_c = ctx.clone();
                let key_c = key.clone();
                let err_c = set_error.clone();
                rm.connect_clicked(move |_| match ctx_c.core.pin_remove(&key_c) {
                    Ok(()) => {
                        err_c(None);
                        ctx_c.rebuild_current_page();
                    }
                    Err(e) => err_c(Some(e.to_string())),
                });
            }
            row.append(&up);
            row.append(&down);
            row.append(&rm);
            pins_card.append(&row);
        }
        stack.append(&pins_sec);
    }

    stack.append(&error_slot);

    // Updates section (`StitchSettingsTabs.swift`: notify-only on Linux; package manager owns binary).
    {
        use crate::plugins_ui::update_check::{self, UpdateCheckOutcome};
        let version = update_check::current_version();
        let (upd_sec, upd_card) = kit::section("Updates");

        let status_slot = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::TINY_GAP as i32)
            .build();
        let status_lbl = kit::note_muted(
            "Your package manager installs updates; Flash only looks for new versions.",
        );
        status_slot.append(&status_lbl);

        let check_btn_holder = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        let check_btn = kit::button("Check for Updates", {
            let status_c = status_lbl.clone();
            let btn_holder = check_btn_holder.clone();
            move || {
                status_c.set_label("Checking for updates\u{2026}");
                let (tx, rx) = std::sync::mpsc::channel();
                crate::panel::spawn_worker("flash-update-check", move || {
                    let _ = tx.send(update_check::check_for_updates(version));
                });
                let status_done = status_c.clone();
                let holder_done = btn_holder.clone();
                gtk4::glib::timeout_add_local(
                    std::time::Duration::from_millis(50),
                    move || match rx.try_recv() {
                        Ok(UpdateCheckOutcome::UpToDate) => {
                            status_done.set_label("Flash is up to date");
                            gtk4::glib::ControlFlow::Break
                        }
                        Ok(UpdateCheckOutcome::Available {
                            version: new_ver,
                            url,
                            ..
                        }) => {
                            status_done.set_label(&format!(
                                "Version {new_ver} is available. Update using your package manager."
                            ));
                            let open_url = url.clone();
                            holder_done.append(&kit::primary_button("Release Notes", move || {
                                crate::actions::spawn_xdg_open_url(&open_url);
                            }));
                            gtk4::glib::ControlFlow::Break
                        }
                        Ok(UpdateCheckOutcome::Failed(msg)) => {
                            status_done.set_label(&msg);
                            gtk4::glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            gtk4::glib::ControlFlow::Continue
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            status_done.set_label("Could not check for updates.");
                            gtk4::glib::ControlFlow::Break
                        }
                    },
                );
            }
        });
        check_btn_holder.append(&check_btn);
        kit::card_row(
            &upd_card,
            &format!("Flash {version}"),
            None,
            false,
            &check_btn_holder,
        );
        status_slot.set_margin_start(css::CARD_PAD_H as i32);
        status_slot.set_margin_end(css::CARD_PAD_H as i32);
        status_slot.set_margin_bottom(css::CARD_COMPACT_PAD_V as i32);
        upd_card.append(&status_slot);

        stack.append(&upd_sec);
    }

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn pin_glyph_btn(glyph: &str, tooltip: &str, color_rgb: u32) -> Button {
    let btn = Button::builder()
        .tooltip_text(tooltip)
        .css_classes(["flash-settings-pin-btn"])
        .build();
    let img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .build();
    if let Some(tex) = icons::ui_glyph_texture(glyph, color_rgb, 1.0, 12) {
        img.set_paintable(Some(&tex));
    }
    btn.set_child(Some(&img));
    btn
}
