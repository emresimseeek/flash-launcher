//! Settings → Integrations page: Browsers (with explicit Native Messaging host install/remove),
//! Passwords (`op` / `bw`), Packages (`pacman` + `paru`/`yay`), Flash Focus controls, and
//! opt-in Media Lyrics privacy toggle (`lrclib.net`).

use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Orientation, Widget};

use crate::integrations::browsers;
use crate::settings::{SettingsContext, css, kit, toml_frag};

fn core_switch(ctx: &Rc<SettingsContext>, key: &'static str) -> gtk4::Button {
    let initial = ctx
        .core
        .setting_get(key)
        .ok()
        .and_then(|raw| toml_frag::decode_bool(&raw))
        .unwrap_or(false);
    let core = ctx.core.clone();
    kit::switch(initial, move |on| {
        let frag = if on { "true" } else { "false" };
        if let Err(err) = core.setting_set(key, frag) {
            crate::panel::show_status_from_worker(format!("Could not save {key}: {err}"));
        }
    })
}

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();

    // Editor Projects section
    let (proj_sec, proj_card) = kit::section("Editor Projects");
    kit::card_row(
        &proj_card,
        "Editor projects",
        Some("VS Code, Cursor, Windsurf (Devin), Zed, JetBrains IDEs"),
        true,
        &core_switch(ctx, "projects.enabled"),
    );
    stack.append(&proj_sec);

    // Obsidian section
    let (obs_sec, obs_card) = kit::section("Obsidian");
    kit::card_row(
        &obs_card,
        "Obsidian",
        Some("Daily notes need Obsidian's Daily notes plugin"),
        true,
        &core_switch(ctx, "obsidian.enabled"),
    );
    stack.append(&obs_sec);

    // Browsers section
    let (br_sec, br_card) = kit::section("Browsers");
    kit::card_row(
        &br_card,
        "Browser History & Bookmarks",
        Some(
            "Read Chromium, Chrome, Brave, Edge, Vivaldi, Firefox, Zen, and LibreWolf profiles (native & Flatpak)",
        ),
        true,
        &core_switch(ctx, "browsers.enabled"),
    );

    let host_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    br_card.append(&host_slot);
    let host_status = kit::note_muted("");
    host_status.set_margin_start(css::CARD_PAD_H as i32);
    host_status.set_visible(false);
    br_sec.append(&host_status);
    populate_browser_hosts(ctx, &host_slot, &host_status);
    stack.append(&br_sec);

    // Shell section
    let (sh_sec, sh_card) = kit::section("Shell");
    kit::card_row(
        &sh_card,
        "Remember shell history",
        Some(
            "Commands run through > are stored locally. Secrets typed on the command line would be saved unless history is off.",
        ),
        true,
        &core_switch(ctx, "shell.history"),
    );
    {
        let ctx_s = ctx.clone();
        let cleared_lbl = kit::note_muted("");
        cleared_lbl.set_visible(false);
        let right = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .build();
        right.append(&cleared_lbl);
        right.append(&kit::button("Clear History", move || {
            match ctx_s.core.clear_shell_history() {
                Ok(()) => {
                    cleared_lbl.set_label("Shell history cleared.");
                    cleared_lbl.set_visible(true);
                }
                Err(e) => crate::panel::show_status_from_worker(e.to_string()),
            }
        }));
        kit::card_row(&sh_card, "Shell history", None, true, &right);
    }
    stack.append(&sh_sec);

    // Terminals section
    let (term_sec, term_card) = kit::section("Terminals");
    {
        let cur = ctx.store.get_string("terminals.preferred");
        let opts: Vec<(String, String)> = flash_core::plugins::terminals::LINUX_TERMINALS
            .iter()
            .map(|t| (t.id.to_owned(), t.name.to_owned()))
            .collect();
        let ctx_t = ctx.clone();
        let dd = kit::dropdown(&opts, &cur, move |val| {
            if let Err(err) = ctx_t.store.set_string("terminals.preferred", &val) {
                crate::panel::show_status_from_worker(err);
            }
        });
        kit::card_row(
            &term_card,
            "Preferred terminal",
            Some("The terminal Flash opens for Run in Terminal and Open in Terminal."),
            true,
            &dd,
        );
    }
    stack.append(&term_sec);

    // Packages section
    let (pkg_sec, pkg_card) = kit::section("Packages");
    let helper_note = match (
        flash_core::plugins::packages::linux::find_pacman().is_some(),
        flash_core::plugins::packages::linux::find_aur_helper(),
    ) {
        (true, Some((h, _))) => format!(
            "pacman + {} detected. Install, remove, and upgrade always open your terminal.",
            h.binary()
        ),
        (true, None) => {
            "pacman detected. Install, remove, and upgrade always open your terminal.".to_owned()
        }
        (false, _) => "pacman was not found on this system.".to_owned(),
    };
    kit::card_row(
        &pkg_card,
        "Packages",
        Some(&helper_note),
        true,
        &core_switch(ctx, "packages.enabled"),
    );
    stack.append(&pkg_sec);

    // Passwords section
    let (pw_sec, pw_card) = kit::section("Passwords");
    let has_op = find_in_path("op");
    let has_bw = find_in_path("bw");
    kit::card_row(
        &pw_card,
        "1Password",
        Some(if has_op {
            "Uses the local 1Password CLI (`op`) to search and copy secrets"
        } else {
            "1Password CLI (`op`) not found on PATH"
        }),
        true,
        &core_switch(ctx, "onepassword.enabled"),
    );
    kit::card_row(
        &pw_card,
        "Clear copied secret after",
        Some("Applies to 1Password passwords and one-time codes"),
        true,
        &clear_after_dropdown(ctx, "onepassword.clear_after_s"),
    );
    kit::card_row(
        &pw_card,
        "Bitwarden",
        Some(if has_bw {
            "Uses the local Bitwarden CLI (`bw`) with an in-RAM session key"
        } else {
            "Bitwarden CLI (`bw`) not found on PATH"
        }),
        true,
        &core_switch(ctx, "bitwarden.enabled"),
    );
    kit::card_row(
        &pw_card,
        "Clear copied secret after",
        Some("Applies to Bitwarden passwords and one-time codes"),
        true,
        &clear_after_dropdown(ctx, "bitwarden.clear_after_s"),
    );
    {
        let cur = ctx.store.get_int("bitwarden.lock_after_min");
        let ctx_b = ctx.clone();
        let st = kit::stepper_row(cur, 1, 480, move |val| {
            if let Err(err) = ctx_b.store.set_int("bitwarden.lock_after_min", val) {
                crate::panel::show_status_from_worker(err);
            }
        });
        kit::card_row(
            &pw_card,
            "Lock vault after (minutes)",
            Some("Locks the in-memory Bitwarden session after inactivity"),
            true,
            &st,
        );
    }
    stack.append(&pw_sec);

    // Flash Focus section
    let (foc_sec, foc_card) = kit::section("Flash Focus");
    kit::card_row(
        &foc_card,
        "Restore Closed Apps",
        Some("Reopen apps gently closed by Focus when the session ends"),
        true,
        &core_switch(ctx, "focus.restore_terminated_apps"),
    );
    let focus_btns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let toggle_btn = kit::button("Toggle", || {
        crate::panel::with_app_state(|st| {
            if let Err(e) = st.integrations.focus.toggle() {
                st.set_status(&e);
            }
        });
    });
    let snooze_btn = kit::button("Snooze 5m", || {
        crate::panel::with_app_state(|st| {
            if let Err(e) = st.integrations.focus.snooze(5) {
                st.set_status(&e);
            }
        });
    });
    let extend_btn = kit::button("+5m", || {
        crate::panel::with_app_state(|st| {
            if let Err(e) = st.integrations.focus.extend(5) {
                st.set_status(&e);
            }
        });
    });
    let end_btn = kit::button("End", || {
        crate::panel::with_app_state(|st| {
            if let Err(e) = st.integrations.focus.complete() {
                st.set_status(&e);
            }
        });
    });
    focus_btns.append(&toggle_btn);
    focus_btns.append(&snooze_btn);
    focus_btns.append(&extend_btn);
    focus_btns.append(&end_btn);
    kit::card_row(
        &foc_card,
        "Focus Session",
        Some("Start, snooze, extend, or finish a Focus session (app & site rules apply gently)"),
        true,
        &focus_btns,
    );
    stack.append(&foc_sec);

    // Media Privacy section
    let (med_sec, med_card) = kit::section("Media & Lyrics");
    let data_dir = ctx.core.data_dir().to_path_buf();
    let lyrics_on = crate::media::lyrics::is_lyrics_enabled(&data_dir);
    let data_dir_c = data_dir.clone();
    let lyrics_toggle = kit::switch(lyrics_on, move |on| {
        if let Err(e) = crate::media::lyrics::set_lyrics_enabled(&data_dir_c, on) {
            crate::panel::show_status_from_worker(e);
        }
    });
    kit::card_row(
        &med_card,
        "Fetch Lyrics from lrclib.net",
        Some(
            "Off by default. Sends track title, artist, album, and duration over HTTPS when turned on.",
        ),
        true,
        &lyrics_toggle,
    );
    stack.append(&med_sec);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn populate_browser_hosts(ctx: &Rc<SettingsContext>, slot: &GtkBox, status: &gtk4::Label) {
    while let Some(c) = slot.first_child() {
        slot.remove(&c);
    }
    let rows = match browsers::list_browsers(&ctx.core) {
        Ok((_, r)) => r,
        Err(e) => {
            status.set_text(&e);
            status.set_visible(true);
            return;
        }
    };
    let detected: Vec<_> = rows
        .into_iter()
        .filter(|r| r.detected || r.installed)
        .collect();
    if detected.is_empty() {
        let note = kit::note_muted("No supported browser profiles detected.");
        note.set_margin_start(css::CARD_PAD_H as i32);
        note.set_margin_top(6);
        note.set_margin_bottom(8);
        slot.append(&note);
        return;
    }

    for row in detected {
        let ctx_c = ctx.clone();
        let slot_c = slot.clone();
        let status_c = status.clone();
        let browser_id = row.id.clone();
        let is_installed = row.installed;
        let btn_label = if is_installed {
            "Remove Host"
        } else {
            "Install Host"
        };
        let desc = if is_installed {
            "Native Messaging host manifest installed"
        } else {
            "Click to install Native Messaging host manifest (flash-cli browser-host)"
        };
        let btn = kit::button(btn_label, move || {
            let core = ctx_c.core.clone();
            let id = browser_id.clone();
            let ctx_r = ctx_c.clone();
            let slot_r = slot_c.clone();
            let status_r = status_c.clone();
            status_c.set_text("Updating browser manifest\u{2026}");
            status_c.set_visible(true);
            let (tx, rx) = std::sync::mpsc::channel();
            crate::panel::spawn_worker("flash-browser-host", move || {
                let res = if is_installed {
                    browsers::uninstall_native_host(&core, &id)
                } else {
                    browsers::install_native_host(&core, &id)
                };
                let _ = tx.send(res);
            });
            glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
                match rx.try_recv() {
                    Ok(Ok(msg)) | Ok(Err(msg)) => {
                        status_r.set_text(&msg);
                        status_r.set_visible(true);
                        populate_browser_hosts(&ctx_r, &slot_r, &status_r);
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        status_r.set_text("Browser host worker ended unexpectedly.");
                        status_r.set_visible(true);
                        glib::ControlFlow::Break
                    }
                }
            });
        });
        kit::card_row(slot, &row.name, Some(desc), true, &btn);
    }
}

fn clear_after_dropdown(ctx: &Rc<SettingsContext>, key: &'static str) -> gtk4::MenuButton {
    let cur = ctx.store.get_int(key);
    let presets: &[(i64, &str)] = &[
        (0, "Never"),
        (30, "30 seconds"),
        (90, "90 seconds"),
        (180, "3 minutes"),
        (600, "10 minutes"),
    ];
    let mut opts: Vec<(String, String)> = presets
        .iter()
        .map(|&(s, l)| (s.to_string(), l.to_owned()))
        .collect();
    if !presets.iter().any(|&(s, _)| s == cur) {
        opts.push((cur.to_string(), format!("{cur} seconds")));
    }
    let ctx_c = ctx.clone();
    kit::dropdown(&opts, &cur.to_string(), move |val| {
        if let Ok(n) = val.parse::<i64>()
            && let Err(err) = ctx_c.store.set_int(key, n)
        {
            crate::panel::show_status_from_worker(err);
        }
    })
}

fn find_in_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|d| d.join(name).is_file())
}
