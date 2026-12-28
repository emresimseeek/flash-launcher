//! Settings > App Actions page for Linux: desktop automation readiness (Hyprland IPC, Wayland
//! data-control, MPRIS2) and connected Linux applications (browsers, media players, terminals,
//! password managers). Linux has no per-app OS automation prompts like other desktops, so this
//! page reports real live capabilities and links directly to each app's configuration.

use std::rc::Rc;
use std::sync::Arc;

use flash_core::plugins::terminals::LINUX_TERMINALS;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, Widget};

use crate::integrations::browsers;
use crate::media::MprisService;
use crate::settings::{SettingsContext, SettingsPage, css, kit};

struct AppActionsSnapshot {
    browsers: Vec<(String, bool)>,
    mpris_players: Vec<String>,
    installed_terminals: Vec<(String, String)>,
    has_op: bool,
    has_bw: bool,
}

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();

    // Window Control & Input card (Linux counterpart to Accessibility)
    let (sys_sec, sys_card) = kit::section("Window Control & Input");
    let has_hypr = crate::hyprland::socket_path().is_some();
    kit::card_row(
        &sys_card,
        "Typing, pasting and windows",
        Some(if has_hypr {
            "Hyprland IPC is active for window placement, open windows, focus, and auto-paste (sendshortcut)."
        } else {
            "Hyprland IPC socket not found. Window placement and auto-paste require a Hyprland session."
        }),
        true,
        &status_badge(
            if has_hypr { "Ready" } else { "Unavailable" },
            has_hypr,
            !has_hypr,
        ),
    );

    let has_data_control = gdk::Display::default()
        .and_then(|d| d.downcast::<gdk4_wayland::WaylandDisplay>().ok())
        .is_some_and(|w| {
            w.query_registry("ext_data_control_manager_v1")
                || w.query_registry("zwlr_data_control_manager_v1")
        });
    kit::card_row(
        &sys_card,
        "Clipboard & selection",
        Some(if has_data_control {
            "Wayland data-control protocol is available for background clipboard history and selection reading."
        } else {
            "Wayland data-control protocol was not advertised by your compositor."
        }),
        true,
        &status_badge(
            if has_data_control { "Ready" } else { "Limited" },
            has_data_control,
            !has_data_control,
        ),
    );
    stack.append(&sys_sec);

    // Connected Linux Apps card (populated off the GTK thread)
    let (apps_sec, apps_card) = kit::section("Automation");
    let loading_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    loading_row.append(&kit::note_muted("Checking installed Linux apps\u{2026}"));
    apps_card.append(&loading_row);
    stack.append(&apps_sec);

    // Footer card explaining how Linux app actions work
    let foot_card = kit::card();
    let foot_row = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    foot_row.append(&kit::note_muted(
        "On Linux, app actions use compositor IPC (Hyprland), D-Bus (MPRIS2), and browser Native Messaging hosts rather than per-app OS permission popups.",
    ));
    foot_card.append(&foot_row);
    stack.append(&foot_card);

    let preferred_term = ctx.store.get_string("terminals.preferred");
    let core = Arc::clone(&ctx.core);
    let (tx, rx) = std::sync::mpsc::channel();
    crate::panel::spawn_worker("flash-app-actions-scan", move || {
        let browsers = browsers::list_browsers(&core)
            .ok()
            .map(|(_, rows)| {
                rows.into_iter()
                    .filter(|r| r.detected || r.installed)
                    .map(|r| (r.name, r.installed))
                    .collect()
            })
            .unwrap_or_default();
        let mpris = MprisService::new(Arc::clone(&core));
        let mpris_players: Vec<String> = mpris
            .refresh_sync()
            .into_iter()
            .map(|t| {
                if t.app_name.is_empty() {
                    t.bus_name
                } else {
                    t.app_name
                }
            })
            .collect();
        let installed_terminals = LINUX_TERMINALS
            .iter()
            .filter(|t| find_in_path(t.id))
            .map(|t| (t.id.to_owned(), t.name.to_owned()))
            .collect();
        let has_op = find_in_path("op");
        let has_bw = find_in_path("bw");
        let _ = tx.send(AppActionsSnapshot {
            browsers,
            mpris_players,
            installed_terminals,
            has_op,
            has_bw,
        });
    });

    let ctx_c = ctx.clone();
    let card_c = apps_card.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
        match rx.try_recv() {
            Ok(snap) => {
                while let Some(c) = card_c.first_child() {
                    card_c.remove(&c);
                }
                populate_apps_card(&ctx_c, &card_c, snap, &preferred_term);
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                while let Some(c) = card_c.first_child() {
                    card_c.remove(&c);
                }
                card_c.append(&kit::note_error("Failed to inspect installed apps."));
                glib::ControlFlow::Break
            }
        }
    });

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn populate_apps_card(
    ctx: &Rc<SettingsContext>,
    card: &GtkBox,
    snap: AppActionsSnapshot,
    preferred_term: &str,
) {
    // Browsers
    for (name, installed) in &snap.browsers {
        let right = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        right.append(&status_badge(
            if *installed {
                "Connected"
            } else {
                "Host Not Installed"
            },
            *installed,
            !*installed,
        ));
        let ctx_n = ctx.clone();
        right.append(&kit::button("Manage\u{2026}", move || {
            ctx_n.navigate_to(SettingsPage::Integrations);
        }));
        kit::card_row(
            card,
            name,
            Some("Open tabs, front tab, and Focus website blocking"),
            true,
            &right,
        );
    }

    // Active MPRIS2 media players
    if snap.mpris_players.is_empty() {
        kit::card_row(
            card,
            "Media Players (MPRIS2)",
            Some("Play/pause, skip, seek, and Now Playing widget"),
            true,
            &status_badge("No active player", false, false),
        );
    } else {
        for player in &snap.mpris_players {
            kit::card_row(
                card,
                player,
                Some("MPRIS2 media controls and Now Playing"),
                true,
                &status_badge("Active", true, false),
            );
        }
    }

    // Installed terminals
    if snap.installed_terminals.is_empty() {
        kit::card_row(
            card,
            "Terminals",
            Some("Open in Terminal and Run in Terminal"),
            true,
            &status_badge("None detected", false, true),
        );
    } else {
        for (id, name) in &snap.installed_terminals {
            let is_pref = id == preferred_term;
            let right = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .valign(Align::Center)
                .build();
            right.append(&status_badge(
                if is_pref { "Preferred" } else { "Available" },
                true,
                false,
            ));
            let ctx_n = ctx.clone();
            right.append(&kit::button("Configure\u{2026}", move || {
                ctx_n.navigate_to(SettingsPage::Integrations);
            }));
            kit::card_row(
                card,
                name,
                Some("Open in Terminal and Run in Terminal"),
                true,
                &right,
            );
        }
    }

    // Password managers CLI
    for (name, present, cli) in [
        ("1Password", snap.has_op, "op"),
        ("Bitwarden", snap.has_bw, "bw"),
    ] {
        let desc = if present {
            format!("Local CLI (`{cli}`) available on PATH")
        } else {
            format!("CLI (`{cli}`) not found on PATH")
        };
        let right = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        right.append(&status_badge(
            if present { "Ready" } else { "Not Installed" },
            present,
            !present,
        ));
        let ctx_n = ctx.clone();
        right.append(&kit::button("Configure\u{2026}", move || {
            ctx_n.navigate_to(SettingsPage::Integrations);
        }));
        kit::card_row(card, name, Some(&desc), true, &right);
    }
}

fn status_badge(text: &str, ok: bool, muted: bool) -> Label {
    let tone = if ok {
        "success"
    } else if muted {
        "warning"
    } else {
        "accent"
    };
    Label::builder()
        .label(text)
        .valign(Align::Center)
        .css_classes(["flash-dict-pill-badge", tone])
        .build()
}

fn find_in_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|d| d.join(name).is_file())
}
