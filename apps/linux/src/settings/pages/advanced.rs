//! Advanced page matching `StitchAdvancedTab` in `StitchSettingsAdvancedTab.swift`.

use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;

const MIN_REM_PX: i64 = 1;
const MAX_REM_PX: i64 = 100;
const MIN_PASSWORD_LEN: i64 = 8;
const MAX_PASSWORD_LEN: i64 = 128;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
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

    // Behavior
    let (beh_sec, beh_card) = kit::section("Behavior");
    {
        let learning = ctx.store.get_bool("core.learning");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(learning, move |on| {
            err_c(ctx_c.store.set_bool("core.learning", on).err());
        });
        kit::card_row(
            &beh_card,
            "Learn from Usage",
            Some("Boost frequently opened apps and commands"),
            true,
            &sw,
        );
    }
    {
        let nav = ctx.store.get_string("launcher.navigation_keys");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let seg = kit::segmented_control(
            &[("standard", "Standard"), ("vim", "Vim")],
            &nav,
            move |val| {
                err_c(
                    ctx_c
                        .store
                        .set_string("launcher.navigation_keys", &val)
                        .err(),
                );
            },
        );
        kit::card_row(
            &beh_card,
            "Navigation Keys",
            Some("Arrow keys plus Ctrl+N / P (Standard) or Ctrl+J / K (Vim)"),
            true,
            &seg,
        );
    }
    {
        let dev = ctx.store.get_bool("core.developer_mode");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(dev, move |on| {
            err_c(ctx_c.store.set_bool("core.developer_mode", on).err());
            ctx_c.rebuild_current_page();
        });
        kit::card_row(
            &beh_card,
            "Developer Mode",
            Some("Load local extensions and view extra logs"),
            true,
            &sw,
        );
        if dev {
            let folder_raw = ctx.store.get_string("plugins.create_folder");
            let folder_display = if folder_raw.is_empty() {
                "~/Developer/Flash Plugins".to_owned()
            } else {
                folder_raw
            };
            let ctx_f = ctx.clone();
            let err_f = set_error.clone();
            let choose_btn = kit::button("Choose\u{2026}", move || {
                let dialog = gtk4::FileDialog::builder()
                    .title("Choose Plugin Folder")
                    .modal(true)
                    .build();
                let ctx_d = ctx_f.clone();
                let err_d = err_f.clone();
                dialog.select_folder(
                    Some(&ctx_f.window),
                    gtk4::gio::Cancellable::NONE,
                    move |res| {
                        let Ok(folder) = res else {
                            return;
                        };
                        let Some(path) = folder.path() else {
                            return;
                        };
                        let path_s = path.to_string_lossy().into_owned();
                        err_d(
                            ctx_d
                                .store
                                .set_string("plugins.create_folder", &path_s)
                                .err(),
                        );
                        ctx_d.rebuild_current_page();
                    },
                );
            });
            kit::card_row(
                &beh_card,
                "Plugin Folder",
                Some(&folder_display),
                true,
                &choose_btn,
            );

            let author_val = ctx.store.get_string("plugins.author");
            let author_ed = kit::entry("Your name", &author_val, css::ROW_FIELD_WIDTH as i32);
            let ctx_a = ctx.clone();
            let err_a = set_error.clone();
            author_ed.connect_activate(move |e| {
                err_a(
                    ctx_a
                        .store
                        .set_string("plugins.author", e.text().trim())
                        .err(),
                );
            });
            kit::card_row(
                &beh_card,
                "Author",
                Some("Written into each new plugin's manifest (press Enter to save)"),
                true,
                &author_ed,
            );

            let editor_val = ctx.store.get_string("plugins.editor");
            let editor_opts = vec![
                ("".to_owned(), "Automatic".to_owned()),
                ("code".to_owned(), "Visual Studio Code".to_owned()),
                ("cursor".to_owned(), "Cursor".to_owned()),
                ("zed".to_owned(), "Zed".to_owned()),
            ];
            let ctx_e = ctx.clone();
            let err_e = set_error.clone();
            let editor_dd = kit::dropdown(&editor_opts, &editor_val, move |val| {
                err_e(ctx_e.store.set_string("plugins.editor", &val).err());
            });
            kit::card_row(
                &beh_card,
                "Editor",
                Some("Opens a plugin's folder after it is created"),
                true,
                &editor_dd,
            );
        }
    }
    stack.append(&beh_sec);

    // Calculator
    let (calc_sec, calc_card) = kit::section("Calculator");
    {
        let hist = ctx.store.get_bool("calculator.history");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(hist, move |on| {
            err_c(ctx_c.store.set_bool("calculator.history", on).err());
        });
        kit::card_row(
            &calc_card,
            "Keep History",
            Some("Remember results you copied"),
            true,
            &sw,
        );
    }
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let btn = kit::button("Clear\u{2026}", move || {
            confirm_sheet(
                &ctx_c,
                "Clear calculator history?",
                "Delete every saved calculation result.",
                "Delete All",
                {
                    let ctx_k = ctx_c.clone();
                    let err_k = err_c.clone();
                    move || {
                        err_k(ctx_k.core.calc_history_clear().err().map(|e| e.to_string()));
                        ctx_k.sheets.dismiss();
                    }
                },
            );
        });
        kit::card_row(
            &calc_card,
            "Clear History",
            Some("Delete every saved result"),
            true,
            &btn,
        );
    }
    {
        let sep = ctx.store.get_string("calculator.decimal_separator");
        let opts = vec![
            ("auto".to_owned(), "Automatic".to_owned()),
            (".".to_owned(), "Dot".to_owned()),
            (",".to_owned(), "Comma".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &sep, move |val| {
            err_c(
                ctx_c
                    .store
                    .set_string("calculator.decimal_separator", &val)
                    .err(),
            );
        });
        kit::card_row(
            &calc_card,
            "Decimal Separator",
            Some("How numbers are read and written"),
            true,
            &dd,
        );
    }
    {
        let rem = ctx.store.get_int("calculator.rem_px");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let st = kit::stepper_row(rem, MIN_REM_PX, MAX_REM_PX, move |val| {
            err_c(ctx_c.store.set_int("calculator.rem_px", val).err());
        });
        kit::card_row(
            &calc_card,
            "Pixels per rem",
            Some("Base size for px and rem conversions"),
            true,
            &st,
        );
    }
    {
        let online = ctx.store.get_bool("calculator.online_rates");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(online, move |on| {
            err_c(ctx_c.store.set_bool("calculator.online_rates", on).err());
        });
        kit::card_row(
            &calc_card,
            "Online Rates",
            Some("Fetch currency rates and your public IP"),
            true,
            &sw,
        );
    }
    {
        let rates = ctx.core.rates_status().ok();
        let has_key = rates
            .as_ref()
            .is_some_and(|r| r.flags & flash_core::rates::RATES_FLAG_KEY_STORED != 0);
        let status_txt = if has_key {
            "API key stored in system keyring"
        } else {
            "Optional CoinGecko Demo API key for higher rate limits"
        };
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        let pw = gtk4::PasswordEntry::builder()
            .placeholder_text(if has_key {
                "Stored (replace\u{2026})"
            } else {
                "Optional"
            })
            .show_peek_icon(true)
            .width_request(css::ROW_FIELD_WIDTH as i32)
            .css_classes(["flash-settings-entry"])
            .build();
        {
            let ctx_k = ctx.clone();
            let err_k = set_error.clone();
            pw.connect_activate(move |e| {
                let raw = e.text().trim().to_owned();
                if raw.is_empty() {
                    return;
                }
                e.set_text("");
                match ctx_k.core.rates_key_set(Some(&raw)) {
                    Ok(()) => {
                        err_k(None);
                        ctx_k.rebuild_current_page();
                    }
                    Err(err) => err_k(Some(format!("{err:?}"))),
                }
            });
        }
        row.append(&pw);
        if has_key {
            let ctx_cl = ctx.clone();
            let err_cl = set_error.clone();
            row.append(&kit::button("Clear", move || {
                match ctx_cl.core.rates_key_set(None) {
                    Ok(()) => {
                        err_cl(None);
                        ctx_cl.rebuild_current_page();
                    }
                    Err(err) => err_cl(Some(format!("{err:?}"))),
                }
            }));
        }
        row.append(&kit::button("Get Key\u{2026}", || {
            crate::actions::spawn_xdg_open_url("https://www.coingecko.com/en/developers/dashboard");
        }));
        kit::card_row(
            &calc_card,
            "CoinGecko API Key",
            Some(status_txt),
            true,
            &row,
        );
    }
    stack.append(&calc_sec);

    // Generated Passwords
    let (pw_sec, pw_card) = kit::section("Generated Passwords");
    {
        let len = ctx.store.get_int("devtools.password_length");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let st = kit::stepper_row(len, MIN_PASSWORD_LEN, MAX_PASSWORD_LEN, move |val| {
            err_c(ctx_c.store.set_int("devtools.password_length", val).err());
        });
        kit::card_row(
            &pw_card,
            "Length",
            Some("Characters in each generated password"),
            true,
            &st,
        );
    }
    {
        let syms = ctx.store.get_bool("devtools.password_symbols");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(syms, move |on| {
            err_c(ctx_c.store.set_bool("devtools.password_symbols", on).err());
        });
        kit::card_row(
            &pw_card,
            "Include Symbols",
            Some("!#$%&*+-=?@^_"),
            true,
            &sw,
        );
    }
    stack.append(&pw_sec);

    // Network
    let (net_sec, net_card) = kit::section("Network");
    {
        let raw_proxy = ctx.store.get_string("network.proxy");
        let proxy_mode = match raw_proxy.as_str() {
            "system" | "" => "system",
            "off" => "off",
            _ => "manual",
        };
        let opts = vec![
            ("system".to_owned(), "Use System Settings".to_owned()),
            ("off".to_owned(), "No Proxy".to_owned()),
            ("manual".to_owned(), "Manual".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, proxy_mode, move |val| {
            let next = match val.as_str() {
                "manual" => "http://127.0.0.1:8080",
                "off" => "off",
                _ => "system",
            };
            if let Err(e) = ctx_c.store.set_string("network.proxy", next) {
                err_c(Some(e));
                return;
            }
            err_c(None);
            ctx_c.rebuild_current_page();
        });
        kit::card_row(
            &net_card,
            "Proxy",
            Some("Used for Flash's own requests"),
            true,
            &dd,
        );
        if proxy_mode == "manual" {
            let ed = kit::entry("http://host:port", &raw_proxy, css::ROW_FIELD_WIDTH as i32);
            let ctx_m = ctx.clone();
            let err_m = set_error.clone();
            ed.connect_activate(move |e| {
                let txt = e.text().trim().to_owned();
                err_m(ctx_m.store.set_string("network.proxy", &txt).err());
            });
            kit::card_row(
                &net_card,
                "Proxy Address",
                Some("Press Enter to save (http://host:port)"),
                true,
                &ed,
            );
        }
    }
    stack.append(&net_sec);

    // Web Panel (embedded WebKit data is unavailable on Linux; history clearing works via core)
    let (web_sec, web_card) = kit::section("Web Panel");
    {
        let keep = ctx.store.get_bool("web.history");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(keep, move |on| {
            err_c(ctx_c.store.set_bool("web.history", on).err());
        });
        kit::card_row(
            &web_card,
            "Keep Web History",
            Some("Pages opened through Flash's web actions"),
            true,
            &sw,
        );
    }
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let btn = kit::button("Clear\u{2026}", move || {
            confirm_sheet(
                &ctx_c,
                "Clear web history?",
                "Forget every page visited through Flash.",
                "Clear Web History",
                {
                    let ctx_k = ctx_c.clone();
                    let err_k = err_c.clone();
                    move || {
                        err_k(ctx_k.core.web_history_clear().err().map(|e| e.to_string()));
                        ctx_k.sheets.dismiss();
                    }
                },
            );
        });
        kit::card_row(
            &web_card,
            "Clear Web History",
            Some("Forget every page visited"),
            true,
            &btn,
        );
    }
    stack.append(&web_sec);

    // Files
    let (files_sec, files_card) = kit::section("Files");
    {
        let data_dir = ctx.core.data_dir().to_path_buf();
        let err_c = set_error.clone();
        let open_cfg = kit::button("Open File", move || {
            let cfg = data_dir.join("config.toml");
            err_c(spawn_xdg_open(&cfg.to_string_lossy()).err());
        });
        kit::card_row(
            &files_card,
            "Settings File",
            Some("Edit Flash's settings file in a text editor"),
            true,
            &open_cfg,
        );
    }
    {
        let data_dir = ctx.core.data_dir().to_path_buf();
        let err_c = set_error.clone();
        let open_logs = kit::button("Open Folder", move || {
            let logs = data_dir.join("logs");
            let target = if logs.exists() {
                logs
            } else {
                data_dir.clone()
            };
            err_c(spawn_xdg_open(&target.to_string_lossy()).err());
        });
        kit::card_row(
            &files_card,
            "Logs",
            Some("Diagnostics to attach to a bug report"),
            true,
            &open_logs,
        );
    }
    stack.append(&files_sec);

    // Open Source
    let (oss_sec, oss_card) = kit::section("Open Source");
    kit::card_row(
        &oss_card,
        "Star Flash on GitHub",
        Some("Flash is open source; a star helps others find it"),
        true,
        &kit::button("Star", || {
            crate::actions::spawn_xdg_open_url("https://github.com/emresimseeek/flash-launcher");
        }),
    );
    stack.append(&oss_sec);

    // Clear Learned History action at bottom
    let clear_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .halign(Align::End)
        .margin_end(css::CARD_PAD_H as i32)
        .build();
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        clear_row.append(&kit::danger_text_button("Clear Learned History\u{2026}", move || {
            confirm_sheet(
                &ctx_c,
                "Clear learned history?",
                "Flash forgets what you opened, how often, and your recent searches. Pins, aliases and hotkeys stay.",
                "Clear",
                {
                    let ctx_k = ctx_c.clone();
                    let err_k = err_c.clone();
                    move || {
                        err_k(ctx_k.core.clear_learned().err().map(|e| e.to_string()));
                        ctx_k.sheets.dismiss();
                    }
                },
            );
        }));
    }
    stack.append(&clear_row);
    stack.append(&error_slot);

    kit::page_scroll(css::ADVANCED_MAX_WIDTH, &stack).upcast()
}

pub fn confirm_sheet(
    ctx: &Rc<SettingsContext>,
    title: &str,
    message: &str,
    action_label: &str,
    on_confirm: impl Fn() + 'static,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(message));
    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));
    let confirm = kit::primary_button(action_label, on_confirm);
    footer.append(&confirm);
    body.append(&footer);
    ctx.sheets.show(title, &body);
}

fn spawn_xdg_open(target: &str) -> Result<(), String> {
    match Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            Ok(())
        }
        Err(e) => Err(format!("Failed to open path: {e}")),
    }
}
