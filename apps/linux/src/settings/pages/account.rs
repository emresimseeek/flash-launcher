//! Settings > Account page matching `StitchSettingsAccountTab.swift`, `AccountModel.swift`,
//! and `SyncSectionView.swift`. Tokens live solely in Secret Service (`secrets.rs`).

use std::rc::Rc;

use flash_core::cloud::{
    ACCOUNT_FLAG_DELETION_PENDING, ACCOUNT_FLAG_DEVELOPMENT_SERVER, ACCOUNT_FLAG_EMAIL_CHANGE_OPEN,
    ACCOUNT_FLAG_RECOVERY_DUE, ACCOUNT_FLAG_RECOVERY_WAITING, ACCOUNT_FLAG_SERVER,
    ACCOUNT_FLAG_TWO_FACTOR, AccountReason, AccountSnapshot, AccountState,
};
use flash_core::sync_engine::{
    SYNC_FLAG_E2EE, SYNC_FLAG_ENABLED, SYNC_FLAG_PLUGINS, SYNC_FLAG_QUICKLINKS, SYNC_FLAG_SETTINGS,
    SYNC_FLAG_SNIPPETS, SyncConflictAction, SyncReason, SyncRequestKind, SyncState,
};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Image, Label, Orientation, Widget};

use crate::actions;
use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::icons;
use crate::settings::kit;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let set_error: Rc<dyn Fn(Option<String>)> = {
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

    let account = ctx.core.account_snapshot().unwrap_or_default();
    let is_server_configured = account.flags & ACCOUNT_FLAG_SERVER != 0;
    let is_signed_in = account.state == AccountState::SignedIn;

    // Account header card (`StitchAccountTab.accountHeaderCard`).
    let header_card = kit::card();
    let header_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::CARD_PAD_V as i32)
        .valign(Align::Center)
        .css_classes(["flash-settings-row"])
        .build();
    let avatar = Image::builder()
        .pixel_size(40)
        .width_request(40)
        .height_request(40)
        .valign(Align::Center)
        .build();
    if let Some(tex) = icons::avatar_orb_texture(40) {
        avatar.set_paintable(Some(&tex));
    }
    header_row.append(&avatar);

    let text_col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::TINY_GAP as i32)
        .hexpand(true)
        .valign(Align::Center)
        .build();
    build_account_header_text(&text_col, &account, is_server_configured);
    header_row.append(&text_col);

    let actions_col = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    build_account_header_actions(
        ctx,
        &actions_col,
        &account,
        is_server_configured,
        &set_error,
    );
    header_row.append(&actions_col);
    header_card.append(&header_row);
    stack.append(&header_card);

    // Account notices (recovery / deletion / email change).
    if is_signed_in {
        let banners = account_banners(&account);
        if !banners.is_empty() {
            let banner_card = kit::card();
            let col = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::ROW_SPACING as i32)
                .margin_start(css::CARD_PAD_H as i32)
                .margin_end(css::CARD_PAD_H as i32)
                .margin_top(css::CARD_PAD_V as i32)
                .margin_bottom(css::CARD_PAD_V as i32)
                .build();
            for text in banners {
                col.append(&kit::note_error(&text));
            }
            banner_card.append(&col);
            stack.append(&banner_card);
        }
    }

    // Cloud Sync + Connected Devices side-by-side cards (`StitchAccountTab`).
    let columns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SHEET_SPACING as i32)
        .hexpand(true)
        .build();

    let sync_card = build_cloud_sync_card(ctx, is_signed_in, &set_error);
    sync_card.set_hexpand(true);
    columns.append(&sync_card);

    let devices_card = build_devices_card(ctx, is_signed_in);
    devices_card.set_hexpand(true);
    columns.append(&devices_card);

    stack.append(&columns);

    // Optional Client-Side E2EE card (`CloudSyncE2eeCard`).
    stack.append(&build_e2ee_card(ctx, &set_error));
    stack.append(&error_slot);

    if is_signed_in {
        let _ = ctx.core.account_refresh();
    }

    kit::page_scroll(css::ACCOUNT_MAX_WIDTH, &stack).upcast()
}

fn build_account_header_text(col: &GtkBox, acc: &AccountSnapshot, is_server_configured: bool) {
    match acc.state {
        AccountState::SignedIn => {
            let title = if acc.email.is_empty() {
                "Flash Account"
            } else {
                &acc.email
            };
            col.append(
                &Label::builder()
                    .label(title)
                    .xalign(0.0)
                    .css_classes(["flash-settings-module-title"])
                    .build(),
            );
            let two_fa = if acc.flags & ACCOUNT_FLAG_TWO_FACTOR != 0 {
                format!(
                    "Two-factor sign-in: On ({} backup codes left)",
                    acc.backup_codes_left
                )
            } else {
                "Two-factor sign-in: Off".to_owned()
            };
            col.append(&kit::note_muted(&two_fa));
        }
        AccountState::AwaitingApproval => {
            col.append(
                &Label::builder()
                    .label(format!("Approve in browser: {}", acc.user_code))
                    .xalign(0.0)
                    .css_classes(["flash-settings-module-title"])
                    .build(),
            );
            let host = acc
                .verification_uri
                .split_once("://")
                .map_or(acc.verification_uri.as_str(), |(_, rest)| rest);
            col.append(&kit::note_muted(&format!(
                "Check {host} and confirm this code."
            )));
        }
        AccountState::Starting => {
            col.append(
                &Label::builder()
                    .label("Getting sign-in code\u{2026}")
                    .xalign(0.0)
                    .css_classes(["flash-settings-module-title"])
                    .build(),
            );
        }
        AccountState::SigningOut => {
            col.append(
                &Label::builder()
                    .label("Signing out\u{2026}")
                    .xalign(0.0)
                    .css_classes(["flash-settings-module-title"])
                    .build(),
            );
        }
        AccountState::SignedOut => {
            col.append(
                &Label::builder()
                    .label("Flash Account")
                    .xalign(0.0)
                    .css_classes(["flash-settings-module-title"])
                    .build(),
            );
            if is_server_configured {
                col.append(&kit::note_muted(
                    "Sign in to sync settings, snippets, and quicklinks. Flash works without one.",
                ));
                if acc.flags & ACCOUNT_FLAG_DEVELOPMENT_SERVER != 0 && !acc.server_origin.is_empty()
                {
                    col.append(&kit::note_muted(&format!(
                        "Development server: {}",
                        acc.server_origin
                    )));
                }
            } else {
                col.append(&kit::note_muted(
                    "Everything stays on this PC. Sign in only if you want to sync across devices.",
                ));
            }
            if let Some(reason) = account_reason_text(acc.reason, acc.host_status) {
                col.append(&kit::note_error(&reason));
            }
        }
    }
}

fn build_account_header_actions(
    ctx: &Rc<SettingsContext>,
    row: &GtkBox,
    acc: &AccountSnapshot,
    is_server_configured: bool,
    set_error: &Rc<dyn Fn(Option<String>)>,
) {
    match acc.state {
        AccountState::SignedOut => {
            if is_server_configured {
                let ctx_c = ctx.clone();
                let err_c = set_error.clone();
                row.append(&kit::primary_button("Sign In", move || {
                    err_c(ctx_c.core.account_sign_in().err().map(|e| e.to_string()));
                }));
            } else {
                row.append(&kit::keycap_badge("Local Only"));
            }
        }
        AccountState::SignedIn => {
            if !acc.manage_url.is_empty() {
                let url = acc.manage_url.clone();
                row.append(&kit::button("Manage\u{2026}", move || {
                    actions::spawn_xdg_open_url(&url);
                }));
            }
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            row.append(&kit::button("Sign Out", move || {
                err_c(ctx_c.core.account_sign_out().err().map(|e| e.to_string()));
            }));
        }
        AccountState::AwaitingApproval => {
            let url = if !acc.verification_uri_complete.is_empty() {
                acc.verification_uri_complete.clone()
            } else {
                acc.verification_uri.clone()
            };
            if !url.is_empty() {
                row.append(&kit::button("Open Browser", move || {
                    actions::spawn_xdg_open_url(&url);
                }));
            }
            if !acc.user_code.is_empty() {
                let code = acc.user_code.clone();
                row.append(&kit::button("Copy Code", move || {
                    if let Some(display) = gtk4::gdk::Display::default() {
                        display.clipboard().set_text(&code);
                    }
                }));
            }
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            row.append(&kit::button("Cancel", move || {
                err_c(ctx_c.core.account_sign_out().err().map(|e| e.to_string()));
            }));
        }
        AccountState::Starting | AccountState::SigningOut => {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            row.append(&kit::button("Cancel", move || {
                err_c(ctx_c.core.account_sign_out().err().map(|e| e.to_string()));
            }));
        }
    }
}

fn build_cloud_sync_card(
    ctx: &Rc<SettingsContext>,
    is_signed_in: bool,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let card = kit::card();
    let sync = ctx.core.sync_snapshot().ok();
    let enabled = sync
        .as_ref()
        .is_some_and(|s| s.flags & SYNC_FLAG_ENABLED != 0);

    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(enabled, move |next| {
            if next {
                let ctx_k = ctx_c.clone();
                let err_k = err_c.clone();
                let body = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .spacing(css::SHEET_SPACING as i32)
                    .build();
                body.append(&kit::note_muted(
                    "Your settings, aliases, hotkeys, pins, snippets, quicklinks and installed plugins go to your Flash account, up to 10 MB. Clipboard history, the file index, searches and passwords never leave this PC.",
                ));
                let footer = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(css::ROW_SPACING as i32)
                    .halign(Align::End)
                    .build();
                let ctx_cancel = ctx_k.clone();
                footer.append(&kit::button("Cancel", move || {
                    ctx_cancel.sheets.dismiss();
                    ctx_cancel.rebuild_current_page();
                }));
                footer.append(&kit::primary_button("Turn On", move || {
                    err_k(ctx_k.store.set_bool("sync.enabled", true).err());
                    ctx_k.sheets.dismiss();
                    ctx_k.rebuild_current_page();
                }));
                body.append(&footer);
                ctx_c.sheets.show("Turn on sync?", &body);
            } else {
                err_c(ctx_c.store.set_bool("sync.enabled", false).err());
                ctx_c.rebuild_current_page();
            }
        });
        sw.set_sensitive(is_signed_in || enabled);
        kit::card_row(
            &card,
            "Cloud Sync",
            Some(if is_signed_in {
                "Settings, snippets and quicklinks across your devices"
            } else {
                "Sign in to sync"
            }),
            false,
            &sw,
        );
    }

    if let Some(snap) = sync.as_ref()
        && enabled
    {
        for (title, key, bit) in [
            ("Settings & Shortcuts", "sync.settings", SYNC_FLAG_SETTINGS),
            ("Snippets", "sync.snippets", SYNC_FLAG_SNIPPETS),
            ("Quicklinks", "sync.quicklinks", SYNC_FLAG_QUICKLINKS),
            ("Plugins & Features", "sync.plugins", SYNC_FLAG_PLUGINS),
        ] {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let sw = kit::switch(snap.flags & bit != 0, move |on| {
                err_c(ctx_c.store.set_bool(key, on).err());
            });
            kit::card_row(&card, title, None, true, &sw);
        }

        kit::add_divider(&card);
        let meta = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::TINY_GAP as i32)
            .margin_start(css::CARD_PAD_H as i32)
            .margin_end(css::CARD_PAD_H as i32)
            .margin_top(css::CARD_COMPACT_PAD_V as i32)
            .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
            .build();
        let status =
            sync_reason_text(snap.reason, snap.host_status).unwrap_or_else(|| match snap.state {
                SyncState::Off => "Sync is off.".to_owned(),
                SyncState::Syncing => "Syncing\u{2026}".to_owned(),
                _ if snap.last_synced_at <= 0 => "Ready to sync".to_owned(),
                _ => "Synced".to_owned(),
            });
        meta.append(&kit::note_muted(&status));
        meta.append(&kit::note_muted(&format!(
            "{} of {} items \u{00b7} {} of {} bytes",
            snap.items_used, snap.items_limit, snap.bytes_used, snap.bytes_limit
        )));
        if snap.too_large_count > 0 {
            meta.append(&kit::note_error(&format!(
                "{} item(s) too large to sync and stay on this PC.",
                snap.too_large_count
            )));
        }

        let btns = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .margin_top(css::ROW_SPACING as i32)
            .build();
        {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let btn = kit::button("Sync Now", move || {
                err_c(
                    ctx_c
                        .core
                        .sync_request(SyncRequestKind::Now)
                        .err()
                        .map(|e| e.to_string()),
                );
            });
            btn.set_sensitive(snap.state != SyncState::Syncing);
            btns.append(&btn);
        }
        if snap.conflicts_count > 0 {
            let ctx_c = ctx.clone();
            btns.append(&kit::button(
                &format!("Conflicts ({})\u{2026}", snap.conflicts_count),
                move || show_conflicts_sheet(&ctx_c),
            ));
        }
        btns.append(&GtkBox::builder().hexpand(true).build());
        {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            btns.append(&kit::danger_text_button(
                "Delete Synced Data\u{2026}",
                move || {
                    let ctx_k = ctx_c.clone();
                    let err_k = err_c.clone();
                    crate::settings::pages::advanced::confirm_sheet(
                        &ctx_c,
                        "Delete synced data?",
                        "Delete everything synced to your account? Other devices stop syncing and keep their own copies. Nothing on this PC is deleted.",
                        "Delete Synced Data",
                        move || {
                            err_k(
                                ctx_k
                                    .core
                                    .sync_request(SyncRequestKind::Erase)
                                    .err()
                                    .map(|e| e.to_string()),
                            );
                            ctx_k.sheets.dismiss();
                        },
                    );
                },
            ));
        }
        meta.append(&btns);
        card.append(&meta);
    } else if let Some(snap) = sync.as_ref()
        && let Some(reason) = sync_reason_text(snap.reason, snap.host_status)
    {
        kit::add_divider(&card);
        let note = kit::note_muted(&reason);
        note.set_margin_start(css::CARD_PAD_H as i32);
        note.set_margin_end(css::CARD_PAD_H as i32);
        note.set_margin_top(css::CARD_COMPACT_PAD_V as i32);
        note.set_margin_bottom(css::CARD_COMPACT_PAD_V as i32);
        card.append(&note);
    }

    card
}

fn build_devices_card(ctx: &Rc<SettingsContext>, is_signed_in: bool) -> GtkBox {
    let card = kit::card();
    let e2ee_on = ctx
        .core
        .sync_snapshot()
        .is_ok_and(|s| s.flags & SYNC_FLAG_E2EE != 0);
    let host = std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "Linux PC".to_owned());

    kit::card_row(
        &card,
        "Connected Devices",
        Some("This PC"),
        true,
        &kit::keycap_badge("Active"),
    );
    kit::card_row(
        &card,
        &host,
        Some("This PC \u{2022} Active now"),
        true,
        &GtkBox::new(Orientation::Horizontal, 0),
    );
    kit::add_divider(&card);
    let footer = if is_signed_in {
        if e2ee_on {
            "End-to-end encrypted on this PC before upload"
        } else {
            "Encrypted on Flash's servers (optional E2EE available)"
        }
    } else {
        "Nothing leaves this PC"
    };
    let note = kit::note_muted(footer);
    note.set_margin_start(css::CARD_PAD_H as i32);
    note.set_margin_end(css::CARD_PAD_H as i32);
    note.set_margin_top(css::CARD_COMPACT_PAD_V as i32);
    note.set_margin_bottom(css::CARD_COMPACT_PAD_V as i32);
    card.append(&note);
    card
}

fn build_e2ee_card(ctx: &Rc<SettingsContext>, set_error: &Rc<dyn Fn(Option<String>)>) -> GtkBox {
    let (sec, card) = kit::section("End-to-End Encryption (E2EE)");
    let raw = ctx.core.studio_state_json().unwrap_or_default();
    let e2ee = serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.get("cloud_e2ee").cloned())
        .unwrap_or_default();
    let enabled = e2ee
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let has_local_key = e2ee
        .get("has_local_key")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let key_missing = e2ee
        .get("key_missing_error")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        || (enabled && !has_local_key);
    let fingerprint = e2ee
        .get("key_fingerprint")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();

    let desc = if enabled {
        "Synced payloads are encrypted on this computer before upload. Flash servers cannot read them."
    } else {
        "Optional zero-knowledge encryption using a 256-bit keyring key and Recovery Key."
    };
    let head_right = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    if enabled && !fingerprint.is_empty() {
        let tone = if key_missing { "danger" } else { "success" };
        let badge_txt = if key_missing {
            "Key Missing".to_owned()
        } else {
            format!("Key {fingerprint}")
        };
        head_right.append(
            &Label::builder()
                .label(badge_txt)
                .css_classes(["flash-dict-pill-badge", tone])
                .build(),
        );
    }
    kit::card_row(&card, "Client-Side E2EE", Some(desc), true, &head_right);

    let revealed_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
        .visible(false)
        .build();
    card.append(&revealed_slot);

    let btn_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
        .build();

    let show_recovery = {
        let slot = revealed_slot.clone();
        Rc::new(move |key: String| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            slot.append(&kit::note_error(
                "Save this Recovery Key in a password manager \u{2014} it is required to unlock new devices:",
            ));
            slot.append(
                &Label::builder()
                    .label(&key)
                    .xalign(0.0)
                    .wrap(true)
                    .selectable(true)
                    .css_classes(["flash-page-code"])
                    .build(),
            );
            let acts = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            let k_copy = key;
            acts.append(&kit::button("Copy Concealed", move || {
                if let Some(display) = gtk4::gdk::Display::default() {
                    display.clipboard().set_text(&k_copy);
                }
            }));
            let slot_dismiss = slot.clone();
            acts.append(&kit::button("I Saved It", move || {
                while let Some(c) = slot_dismiss.first_child() {
                    slot_dismiss.remove(&c);
                }
                slot_dismiss.set_visible(false);
            }));
            slot.append(&acts);
            slot.set_visible(true);
        })
    };

    if !enabled {
        let ctx_e = ctx.clone();
        let err_e = set_error.clone();
        let show_e = show_recovery.clone();
        btn_row.append(&kit::button("Enable E2EE", move || {
            let cmd = serde_json::json!({ "op": "e2ee_enable" });
            match ctx_e.core.studio_command_json(&cmd.to_string()) {
                Ok(resp) => {
                    err_e(None);
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp)
                        && let Some(rk) = v.get("recovery_key").and_then(|x| x.as_str())
                    {
                        show_e(rk.to_owned());
                    } else {
                        ctx_e.rebuild_current_page();
                    }
                }
                Err(e) => err_e(Some(e.to_string())),
            }
        }));
        let ctx_u = ctx.clone();
        let err_u = set_error.clone();
        btn_row.append(&kit::button(
            "Unlock with Recovery Key\u{2026}",
            move || {
                show_unlock_e2ee_sheet(&ctx_u, &err_u);
            },
        ));
    } else {
        if key_missing {
            let ctx_u = ctx.clone();
            let err_u = set_error.clone();
            btn_row.append(&kit::primary_button(
                "Unlock with Recovery Key",
                move || {
                    show_unlock_e2ee_sheet(&ctx_u, &err_u);
                },
            ));
        } else {
            let ctx_x = ctx.clone();
            let err_x = set_error.clone();
            let show_x = show_recovery;
            btn_row.append(&kit::button("Show Recovery Key", move || {
                let cmd = serde_json::json!({ "op": "e2ee_export_recovery_key" });
                match ctx_x.core.studio_command_json(&cmd.to_string()) {
                    Ok(resp) => {
                        err_x(None);
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp)
                            && let Some(rk) = v.get("recovery_key").and_then(|x| x.as_str())
                        {
                            show_x(rk.to_owned());
                        }
                    }
                    Err(e) => err_x(Some(e.to_string())),
                }
            }));
        }
        btn_row.append(&GtkBox::builder().hexpand(true).build());
        let ctx_d = ctx.clone();
        let err_d = set_error.clone();
        btn_row.append(&kit::danger_text_button(
            "Disable E2EE\u{2026}",
            move || {
                show_disable_e2ee_sheet(&ctx_d, &err_d);
            },
        ));
    }
    card.append(&btn_row);
    sec
}

fn show_unlock_e2ee_sheet(ctx: &Rc<SettingsContext>, set_error: &Rc<dyn Fn(Option<String>)>) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(
        "Enter your FLSH-\u{2026} Recovery Key to store the master key in your system keyring.",
    ));
    let pw = gtk4::PasswordEntry::builder()
        .placeholder_text("FLSH-XXXX-XXXX-\u{2026}")
        .show_peek_icon(true)
        .css_classes(["flash-settings-entry"])
        .build();
    body.append(&pw);
    let err_lbl = kit::note_error("");
    err_lbl.set_visible(false);
    body.append(&err_lbl);

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));
    let ctx_ok = ctx.clone();
    let err_ok = set_error.clone();
    footer.append(&kit::primary_button("Unlock", move || {
        let rk = pw.text().trim().to_owned();
        if rk.is_empty() {
            return;
        }
        let cmd = serde_json::json!({
            "op": "e2ee_unlock_with_recovery_key",
            "recovery_key": rk,
        });
        match ctx_ok.core.studio_command_json(&cmd.to_string()) {
            Ok(_) => {
                err_ok(None);
                ctx_ok.sheets.dismiss();
                ctx_ok.rebuild_current_page();
            }
            Err(e) => {
                err_lbl.set_label(&e.to_string());
                err_lbl.set_visible(true);
            }
        }
    }));
    body.append(&footer);
    ctx.sheets.show("Unlock Encrypted Cloud Sync", &body);
}

fn show_disable_e2ee_sheet(ctx: &Rc<SettingsContext>, set_error: &Rc<dyn Fn(Option<String>)>) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(
        "Future synced changes will no longer be encrypted client-side on this computer.",
    ));
    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));
    let ctx_k = ctx.clone();
    let err_k = set_error.clone();
    footer.append(&kit::button("Disable E2EE", move || {
        let cmd = serde_json::json!({ "op": "e2ee_disable", "delete_key": false });
        err_k(
            ctx_k
                .core
                .studio_command_json(&cmd.to_string())
                .err()
                .map(|e| e.to_string()),
        );
        ctx_k.sheets.dismiss();
        ctx_k.rebuild_current_page();
    }));
    let ctx_rm = ctx.clone();
    let err_rm = set_error.clone();
    footer.append(&kit::danger_text_button(
        "Disable & Remove Local Key",
        move || {
            let cmd = serde_json::json!({ "op": "e2ee_disable", "delete_key": true });
            err_rm(
                ctx_rm
                    .core
                    .studio_command_json(&cmd.to_string())
                    .err()
                    .map(|e| e.to_string()),
            );
            ctx_rm.sheets.dismiss();
            ctx_rm.rebuild_current_page();
        },
    ));
    body.append(&footer);
    ctx.sheets
        .show("Disable Cloud Sync end-to-end encryption?", &body);
}

fn show_conflicts_sheet(ctx: &Rc<SettingsContext>) {
    let _ = ctx.core.sync_request(SyncRequestKind::Conflicts);
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .build();
    let conflicts = ctx.core.sync_conflicts().unwrap_or_default();
    if conflicts.is_empty() {
        body.append(&kit::note_muted("No conflicting items."));
    } else {
        for item in conflicts.iter() {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            let info = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .hexpand(true)
                .build();
            info.append(&Label::builder().label(&item.title).xalign(0.0).build());
            if !item.preview.is_empty() {
                info.append(&kit::note_muted(&item.preview));
            }
            row.append(&info);
            let id = item.id;
            let ctx_r = ctx.clone();
            row.append(&kit::button("Restore", move || {
                let _ = ctx_r
                    .core
                    .sync_resolve_conflict(id, SyncConflictAction::Restore);
                ctx_r.sheets.dismiss();
                ctx_r.rebuild_current_page();
            }));
            let ctx_d = ctx.clone();
            row.append(&kit::danger_text_button("Delete", move || {
                let _ = ctx_d
                    .core
                    .sync_resolve_conflict(id, SyncConflictAction::Delete);
                ctx_d.sheets.dismiss();
                ctx_d.rebuild_current_page();
            }));
            body.append(&row);
        }
    }
    let ctx_done = ctx.clone();
    body.append(&kit::primary_button("Done", move || {
        ctx_done.sheets.dismiss();
    }));
    ctx.sheets.show("Conflicting Items", &body);
}

fn account_banners(acc: &AccountSnapshot) -> Vec<String> {
    let mut out = Vec::new();
    if acc.flags & ACCOUNT_FLAG_RECOVERY_DUE != 0 {
        out.push(
            "Two-factor recovery can now be finished. If this wasn't you, cancel it on the website now."
                .to_owned(),
        );
    } else if acc.flags & ACCOUNT_FLAG_RECOVERY_WAITING != 0 {
        out.push(
            "Someone started turning off two-factor sign-in for your Flash account.".to_owned(),
        );
    }
    if acc.flags & ACCOUNT_FLAG_DELETION_PENDING != 0 {
        out.push("This account is scheduled for deletion. Cancel it on the website.".to_owned());
    }
    if acc.flags & ACCOUNT_FLAG_EMAIL_CHANGE_OPEN != 0 {
        out.push(
            "Your email address was recently changed. The previous address can undo the change on the website."
                .to_owned(),
        );
    }
    out
}

fn account_reason_text(reason: AccountReason, host_status: i32) -> Option<String> {
    match reason {
        AccountReason::None => None,
        AccountReason::Offline => {
            Some("Flash can't reach the server. Check your connection.".to_owned())
        }
        AccountReason::Proxy => Some("The proxy refused the connection.".to_owned()),
        AccountReason::ProxyAutoUnsupported => Some(
            "This network sets its proxy automatically. Set the proxy in Settings > Advanced."
                .to_owned(),
        ),
        AccountReason::Tls => Some("The server's certificate wasn't trusted.".to_owned()),
        AccountReason::Declined => Some("Sign-in was declined in the browser.".to_owned()),
        AccountReason::CodeExpired => Some("The sign-in code expired. Try again.".to_owned()),
        AccountReason::SessionEnded => {
            Some("You were signed out because this PC's session ended on the server.".to_owned())
        }
        AccountReason::SecretStore => Some(format!(
            "Flash couldn't use the system keyring (error {host_status})."
        )),
        AccountReason::Server => Some("The server had a problem. Try again later.".to_owned()),
        AccountReason::RateLimited => {
            Some("Too many attempts. Try again in a few minutes.".to_owned())
        }
        AccountReason::SignOutUnreached => Some(
            "Signed out on this PC. Flash could not reach the server to end the session there."
                .to_owned(),
        ),
    }
}

fn sync_reason_text(reason: SyncReason, host_status: i32) -> Option<String> {
    match reason {
        SyncReason::None => None,
        SyncReason::Offline => {
            Some("Flash can't reach the server. Check your connection.".to_owned())
        }
        SyncReason::Proxy => Some("The proxy refused the connection.".to_owned()),
        SyncReason::ProxyAutoUnsupported => Some(
            "This network sets its proxy automatically. Set the proxy in Settings > Advanced."
                .to_owned(),
        ),
        SyncReason::Tls => Some("The server's certificate wasn't trusted.".to_owned()),
        SyncReason::Server => Some("The server had a problem. Try again later.".to_owned()),
        SyncReason::RateLimited => Some(
            "Sync is temporarily paused because of too many changes. It will resume shortly."
                .to_owned(),
        ),
        SyncReason::StorageFull => Some(
            "Sync storage is full. Delete items or conflicting copies to make room.".to_owned(),
        ),
        SyncReason::GenerationChanged => Some(
            "Synced data was deleted from another device. Turn sync on to upload again.".to_owned(),
        ),
        SyncReason::AccountSwitched => Some(
            "Sync is off because you signed in to another account. Turn it on to merge.".to_owned(),
        ),
        SyncReason::SessionEnded => {
            Some("Sync stopped because this session ended on the server.".to_owned())
        }
        SyncReason::SecretStore => Some(format!(
            "Flash couldn't use the system keyring (error {host_status})."
        )),
        SyncReason::Erased => {
            Some("Synced data was deleted. This PC kept its own copy.".to_owned())
        }
        SyncReason::E2eeKeyMissing => {
            Some("Enter your Sync Recovery Key to decrypt synced data on this PC.".to_owned())
        }
    }
}
