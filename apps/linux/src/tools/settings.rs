//! Settings sections for desktop tools built strictly with `settings::kit*`.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::kit;
use crate::tools::{auto_theme, battery_health, cursor_spotlight, game_mode_guard, night_dim};

pub fn build_tools_sections(
    stack: &GtkBox,
    ctx: &Rc<SettingsContext>,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    let data_dir = ctx.core.data_dir().to_path_buf();

    // Game Mode Guard (matches Windows GeneralPage GameModeCard)
    let (gm_sec, gm_card) = kit::section("Game Mode Guard");
    {
        let cfg = game_mode_guard::load_config(&data_dir);
        let dir = data_dir.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(cfg.enabled, move |on| {
            let mut next = game_mode_guard::load_config(&dir);
            next.enabled = on;
            err_c(game_mode_guard::save_config(&dir, &next).err());
            let dir_app = dir.clone();
            crate::panel::with_app_state(move |st| {
                st.tools.game_mode.set_enabled(&dir_app, on);
            });
        });
        kit::card_row(
            &gm_card,
            "Pause hotkeys during fullscreen apps",
            Some("Watches Hyprland window events with zero polling"),
            true,
            &sw,
        );
    }
    {
        let cfg = game_mode_guard::load_config(&data_dir);
        let entry = gtk4::Entry::builder()
            .text(cfg.excluded.join(", "))
            .placeholder_text("Comma-separated window classes")
            .hexpand(true)
            .css_classes(["flash-settings-input"])
            .build();
        let dir = data_dir.clone();
        entry.connect_changed(move |e| {
            let txt = e.text().to_string();
            let dir_c = dir.clone();
            crate::panel::with_app_state(move |st| {
                st.tools.game_mode.set_excluded_text(&dir_c, &txt);
            });
        });
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .css_classes(["flash-settings-row"])
            .build();
        row.append(&entry);
        gm_card.append(&row);
    }
    stack.append(&gm_sec);

    // Cursor Spotlight & Night Dim
    let (ov_sec, ov_card) = kit::section("Overlays & Appearance");
    {
        let (style, radius) = cursor_spotlight::load_prefs(&data_dir);
        let dir = data_dir.clone();
        let err_c = set_error.clone();
        let seg = kit::segmented_control(
            &[
                ("champagne", "Champagne"),
                ("amber", "Amber"),
                ("crimson", "Crimson"),
            ],
            style.slug(),
            move |val| {
                let s = cursor_spotlight::SpotlightStyle::from_slug(&val);
                let (_, cur_r) = cursor_spotlight::load_prefs(&dir);
                err_c(cursor_spotlight::save_prefs(&dir, s, cur_r).err());
                crate::panel::with_app_state(move |st| st.tools.spotlight.set_prefs(s, cur_r));
            },
        );
        kit::card_row(&ov_card, "Cursor Spotlight style", None, true, &seg);

        let dir_r = data_dir.clone();
        let err_r = set_error.clone();
        let step = kit::stepper_row(
            radius.round() as i64,
            cursor_spotlight::MIN_RADIUS as i64,
            cursor_spotlight::MAX_RADIUS as i64,
            move |val| {
                let (cur_s, _) = cursor_spotlight::load_prefs(&dir_r);
                err_r(cursor_spotlight::save_prefs(&dir_r, cur_s, val as f64).err());
                crate::panel::with_app_state(move |st| {
                    st.tools.spotlight.set_prefs(cur_s, val as f64);
                });
            },
        );
        kit::card_row(&ov_card, "Cursor Spotlight radius (pt)", None, true, &step);
    }
    {
        let (kelvin, dim_pct) = night_dim::load_prefs(&data_dir);
        let dir_k = data_dir.clone();
        let err_k = set_error.clone();
        let k_step = kit::stepper_row(
            i64::from(kelvin),
            i64::from(night_dim::MIN_KELVIN),
            i64::from(night_dim::MAX_KELVIN),
            move |val| {
                let (_, cur_d) = night_dim::load_prefs(&dir_k);
                err_k(night_dim::save_prefs(&dir_k, val as i32, cur_d).err());
                crate::panel::with_app_state(move |st| {
                    let app = st.app.clone();
                    st.tools.night_dim.update_if_active(&app, val as i32, cur_d);
                });
            },
        );
        kit::card_row(&ov_card, "Night Dim warmth (K)", None, true, &k_step);

        let dir_d = data_dir.clone();
        let err_d = set_error.clone();
        let d_step = kit::stepper_row(
            i64::from(dim_pct),
            i64::from(night_dim::MIN_DIM_PCT),
            i64::from(night_dim::MAX_DIM_PCT),
            move |val| {
                let (cur_k, _) = night_dim::load_prefs(&dir_d);
                err_d(night_dim::save_prefs(&dir_d, cur_k, val as i32).err());
                crate::panel::with_app_state(move |st| {
                    let app = st.app.clone();
                    st.tools.night_dim.update_if_active(&app, cur_k, val as i32);
                });
            },
        );
        kit::card_row(&ov_card, "Night Dim extra dim (%)", None, false, &d_step);
    }
    stack.append(&ov_sec);

    // Auto Theme & Battery Health defaults
    let (sys_sec, sys_card) = kit::section("Desktop Tools");
    {
        let cfg = auto_theme::load_config(&data_dir);
        let dir = data_dir.clone();
        let err_c = set_error.clone();
        let seg = kit::segmented_control(
            &[("solar", "Solar"), ("fixed", "Fixed"), ("off", "Off")],
            cfg.mode.slug(),
            move |val| {
                let mut next = auto_theme::load_config(&dir);
                next.mode = auto_theme::ScheduleMode::from_slug(&val);
                err_c(auto_theme::save_config(&dir, &next).err());
            },
        );
        kit::card_row(&sys_card, "Auto Theme schedule", None, true, &seg);
    }
    {
        let cur = battery_health::load_charge_target(&data_dir);
        let dir = data_dir.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(
            &[
                ("0".to_owned(), "Off".to_owned()),
                ("75".to_owned(), "75%".to_owned()),
                ("80".to_owned(), "80%".to_owned()),
                ("85".to_owned(), "85%".to_owned()),
                ("90".to_owned(), "90%".to_owned()),
            ],
            &cur.to_string(),
            move |val| {
                if let Ok(t) = val.parse::<i32>() {
                    err_c(battery_health::save_charge_target(&dir, t).err());
                }
            },
        );
        kit::card_row(
            &sys_card,
            "Battery charge target reminder",
            Some("Shows a reminder in Battery Health when plugged in"),
            true,
            &dd,
        );
    }
    let launchers: &[(&str, &str)] = &[
        ("Display Inspector", "display_inspector"),
        ("Monitor Brightness", "monitor_brightness"),
        ("File Locksmith", "file_locksmith"),
        ("Video Tools", "video_tools"),
        ("Ambient Noise", "ambient_noise"),
        ("Read Aloud", "read_aloud"),
        ("Battery Health", "battery_health"),
        ("Auto Theme", "auto_theme"),
        ("File Shelf", "file_shelf"),
        ("Camera Mirror", "camera_mirror"),
        ("Teleprompter", "teleprompter"),
        ("Break Curtain", "break_curtain"),
        ("Visual Switcher", "visual_switcher"),
    ];
    for (idx, (label, slug)) in launchers.iter().enumerate() {
        let slug_owned = (*slug).to_owned();
        let btn = kit::button("Open", move || {
            let cmd = slug_owned.clone();
            crate::panel::with_app_state(move |st| {
                let outcome = crate::actions::execute(
                    flash_core::Action::FlashCommand(cmd),
                    gtk4::gdk::Display::default().as_ref(),
                );
                st.apply_action_outcome(outcome, false);
            });
        });
        let has_div = idx + 1 < launchers.len();
        kit::card_row(&sys_card, label, None, has_div, btn.upcast_ref::<Widget>());
    }
    stack.append(&sys_sec);
}
