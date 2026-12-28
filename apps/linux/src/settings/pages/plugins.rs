//! Settings > Plugins page matching `PluginsPage.swift`, `PluginReviewSheet.swift`,
//! `PluginSettingsForm.swift`, and `GitFetchSheet.swift`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::abi::{
    PLUGIN_FLAG_GIT, PLUGIN_FLAG_INPUT_CLIPBOARD, PLUGIN_FLAG_INPUT_SELECTION,
    PLUGIN_FLAG_MENU_BAR, PLUGIN_FLAG_MENU_BAR_ON, PLUGIN_FLAG_SIGN_IN,
    PLUGIN_SETTING_FLAG_MISSING, PLUGIN_SETTING_FLAG_REQUIRED, PLUGIN_SETTING_FLAG_SECRET_PROVIDED,
    PLUGIN_SETTING_FLAG_STORED_INVALID, PluginSettingKind, PluginState,
};
use flash_core::oauth::OAuthState;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Label, Orientation, PasswordEntry, PolicyType, ScrolledWindow,
    Widget,
};

use super::plugins_sheets::{
    fetch_git_and_review, load_plugin_help, open_folder_review, show_git_fetch_sheet, start_review,
};
use super::shortcuts::show_alias_sheet;
use crate::actions;
use crate::plugins_ui::decoders::{
    InstalledPluginInfo, PluginSettingInfo, decode_plugin_entries, decode_plugin_settings,
    decode_plugins,
};
use crate::plugins_ui::secrets_bridge::PluginSecretsBridge;
use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::settings::toml_frag;

type RerenderFn = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// `SettingsMetrics.pluginsListWidth` (~240 pt).
const PLUGINS_RAIL_WIDTH: i32 = 240;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let installed = ctx
        .core
        .plugin_list()
        .ok()
        .map(|raw| decode_plugins(&raw))
        .unwrap_or_default();
    let dev_mode = ctx.store.get_bool("core.developer_mode");
    let target_item = ctx
        .take_pending_target(crate::settings::SettingsPage::Plugins)
        .and_then(|t| t.item);
    let initial_id = target_item
        .filter(|id| installed.iter().any(|p| p.id == *id))
        .or_else(|| installed.first().map(|p| p.id.clone()));
    let selected_id = Rc::new(RefCell::new(initial_id));

    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let set_error: Rc<dyn Fn(Option<String>)> = {
        let slot = error_slot.clone();
        Rc::new(move |msg| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some(m) = msg {
                slot.append(&kit::note_error(&m));
            }
        })
    };

    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .hexpand(true)
        .vexpand(true)
        .build();
    let columns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .vexpand(true)
        .build();
    root.append(&columns);
    root.append(&error_slot);

    let inspector_holder = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();

    let rerender_inspector: RerenderFn = Rc::new(RefCell::new(None));

    // Left master rail
    let rail = kit::card();
    rail.set_width_request(PLUGINS_RAIL_WIDTH);
    rail.set_hexpand(false);
    let rail_head = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .margin_start(css::CARD_PAD_V as i32)
        .margin_end(css::CARD_PAD_V as i32)
        .margin_top(css::CARD_COMPACT_PAD_V as i32)
        .margin_bottom(css::CARD_COMPACT_PAD_V as i32)
        .build();
    rail_head.append(
        &Label::builder()
            .label("Installed")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-settings-section-title"])
            .build(),
    );
    {
        let ctx_s = ctx.clone();
        rail_head.append(&kit::button("Store", move || {
            ctx_s.navigate_to(crate::settings::SettingsPage::Store);
        }));
    }
    if dev_mode {
        let ctx_f = ctx.clone();
        let err_f = set_error.clone();
        rail_head.append(&kit::button("Folder", move || {
            open_folder_review(&ctx_f, &err_f);
        }));
        let ctx_g = ctx.clone();
        let err_g = set_error.clone();
        rail_head.append(&kit::button("Git", move || {
            show_git_fetch_sheet(&ctx_g, &err_g);
        }));
    }
    rail.append(&rail_head);
    kit::add_divider(&rail);

    let rail_list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SIDEBAR_ROW_GAP as i32)
        .margin_start(css::SIDEBAR_PAD_H as i32)
        .margin_end(css::SIDEBAR_PAD_H as i32)
        .margin_top(css::SIDEBAR_PAD_H as i32)
        .margin_bottom(css::SIDEBAR_PAD_H as i32)
        .build();

    if installed.is_empty() {
        let msg = if dev_mode {
            "No plugins installed yet."
        } else {
            "No plugins installed yet. Browse the Flash Store or turn on Developer Mode in Advanced settings."
        };
        rail_list.append(&kit::note_muted(msg));
    } else {
        for plugin in &installed {
            let row = build_rail_row(ctx, plugin, &selected_id, &rerender_inspector, &set_error);
            rail_list.append(&row);
        }
    }

    let rail_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .overlay_scrolling(true)
        .vexpand(true)
        .child(&rail_list)
        .build();
    rail.append(&rail_scroll);

    columns.append(&rail);
    columns.append(&inspector_holder);

    let render_inspector: Rc<dyn Fn()> = {
        let ctx_c = ctx.clone();
        let installed_c = installed.clone();
        let sel_c = selected_id.clone();
        let holder = inspector_holder.clone();
        let err_c = set_error.clone();
        Rc::new(move || {
            while let Some(c) = holder.first_child() {
                holder.remove(&c);
            }
            let cur_id = sel_c.borrow().clone();
            let Some(plugin) = cur_id
                .as_deref()
                .and_then(|id| installed_c.iter().find(|p| p.id == id))
            else {
                let empty = kit::card();
                empty.set_vexpand(true);
                empty.append(&kit::note_muted("Select a plugin to configure it."));
                holder.append(&empty);
                return;
            };
            holder.append(&build_inspector(&ctx_c, plugin, dev_mode, &err_c, &sel_c));
        })
    };
    *rerender_inspector.borrow_mut() = Some(render_inspector.clone());
    render_inspector();

    let pad = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-settings-content"])
        .build();
    pad.append(&root);
    pad.upcast()
}

fn build_rail_row(
    ctx: &Rc<SettingsContext>,
    plugin: &InstalledPluginInfo,
    selected_id: &Rc<RefCell<Option<String>>>,
    rerender: &RerenderFn,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let is_sel = selected_id.borrow().as_deref() == Some(plugin.id.as_str());
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .css_classes(if is_sel {
            vec!["flash-sidebar-row", "selected"]
        } else {
            vec!["flash-sidebar-row"]
        })
        .build();

    let btn = Button::builder()
        .hexpand(true)
        .css_classes(["flash-settings-text-btn"])
        .build();
    let col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(1)
        .hexpand(true)
        .build();
    col.append(
        &Label::builder()
            .label(plugin.display_name())
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-title"])
            .build(),
    );
    if !plugin.detail.is_empty() {
        let needs_attn = matches!(
            plugin.state,
            PluginState::NeedsSetup | PluginState::Changed | PluginState::Crashed
        );
        let lbl = Label::builder()
            .label(&plugin.detail)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-desc"])
            .build();
        if needs_attn {
            lbl.add_css_class("danger");
        }
        col.append(&lbl);
    }
    btn.set_child(Some(&col));
    {
        let pid = plugin.id.clone();
        let sel = selected_id.clone();
        let rr = rerender.clone();
        btn.connect_clicked(move |_| {
            *sel.borrow_mut() = Some(pid.clone());
            if let Some(f) = rr.borrow().as_ref() {
                f();
            }
        });
    }
    wrap.append(&btn);

    if !plugin.id.is_empty()
        && !matches!(plugin.state, PluginState::Duplicate | PluginState::OtherOs)
    {
        let on = !matches!(plugin.state, PluginState::Off | PluginState::Crashed);
        let pid = plugin.id.clone();
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        wrap.append(&kit::switch(on, move |next| {
            err_c(
                ctx_c
                    .core
                    .plugin_set_enabled(&pid, next)
                    .err()
                    .map(|e| e.to_string()),
            );
            ctx_c.rebuild_current_page();
        }));
    }
    wrap
}

fn build_inspector(
    ctx: &Rc<SettingsContext>,
    plugin: &InstalledPluginInfo,
    dev_mode: bool,
    set_error: &Rc<dyn Fn(Option<String>)>,
    selected_id: &Rc<RefCell<Option<String>>>,
) -> Widget {
    let card = kit::card();
    card.set_hexpand(true);
    card.set_vexpand(true);

    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        .hexpand(true)
        .build();

    // Header summary
    let head = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_top(css::CARD_PAD_V as i32)
        .margin_bottom(css::CARD_PAD_V as i32)
        .build();

    let top = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    let title_col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::TINY_GAP as i32)
        .hexpand(true)
        .build();
    let title_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .build();
    title_row.append(
        &Label::builder()
            .label(plugin.display_name())
            .css_classes(["flash-settings-module-title"])
            .build(),
    );
    if !plugin.version.is_empty() {
        title_row.append(&kit::keycap_badge(&format!("v{}", plugin.version)));
    }
    if !plugin.author.is_empty() {
        title_row.append(&kit::note_muted(&format!("by {}", plugin.author)));
    }
    title_col.append(&title_row);
    if !plugin.description.is_empty() {
        title_col.append(&kit::note_muted(&plugin.description));
    }
    top.append(&title_col);

    if plugin.state == PluginState::Changed {
        let ctx_r = ctx.clone();
        let err_r = set_error.clone();
        let folder = plugin.folder.clone();
        top.append(&kit::button("Review\u{2026}", move || {
            start_review(&ctx_r, folder.clone(), &err_r);
        }));
    }
    if plugin.has_flag(PLUGIN_FLAG_GIT) && !plugin.source.is_empty() {
        let ctx_u = ctx.clone();
        let err_u = set_error.clone();
        let src = plugin.source.clone();
        top.append(&kit::button("Update", move || {
            fetch_git_and_review(&ctx_u, src.clone(), &err_u);
        }));
    }
    {
        let ctx_rm = ctx.clone();
        let err_rm = set_error.clone();
        let pid = plugin.id.clone();
        top.append(&kit::danger_text_button("Remove", move || {
            let secret_keys: Vec<String> = ctx_rm
                .core
                .plugin_settings(&pid)
                .ok()
                .map(|raw| {
                    decode_plugin_settings(&raw)
                        .into_iter()
                        .filter(|s| s.kind == PluginSettingKind::Secret)
                        .map(|s| s.key)
                        .collect()
                })
                .unwrap_or_default();
            match ctx_rm.core.plugin_remove(&pid) {
                Ok(()) => {
                    PluginSecretsBridge::remove_secrets(pid.clone(), secret_keys);
                    err_rm(None);
                    ctx_rm.rebuild_current_page();
                }
                Err(e) => err_rm(Some(e.to_string())),
            }
        }));
    }
    head.append(&top);

    if dev_mode {
        let path_txt = if plugin.has_flag(PLUGIN_FLAG_GIT) && !plugin.source.is_empty() {
            &plugin.source
        } else {
            &plugin.folder
        };
        head.append(
            &Label::builder()
                .label(path_txt)
                .xalign(0.0)
                .selectable(true)
                .ellipsize(gtk4::pango::EllipsizeMode::Middle)
                .css_classes(["flash-settings-row-desc"])
                .build(),
        );
    }

    if plugin.has_flag(PLUGIN_FLAG_MENU_BAR) {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let pid = plugin.id.clone();
        let sw = kit::switch(plugin.has_flag(PLUGIN_FLAG_MENU_BAR_ON), move |on| {
            err_c(
                ctx_c
                    .core
                    .plugin_menu_set_enabled(&pid, on)
                    .err()
                    .map(|e| e.to_string()),
            );
            crate::tray::bump_menu();
        });
        head.append(&kit::row("Show in Tray", None, true, &sw));
    }
    if plugin.has_flag(PLUGIN_FLAG_INPUT_SELECTION) || plugin.has_flag(PLUGIN_FLAG_INPUT_CLIPBOARD)
    {
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let pid = plugin.id.clone();
        let allowed = plugin.has_flag(flash_core::abi::PLUGIN_FLAG_INPUT_ALLOWED);
        let sw = kit::switch(allowed, move |on| {
            err_c(
                ctx_c
                    .core
                    .plugin_input_allow(&pid, on)
                    .err()
                    .map(|e| e.to_string()),
            );
        });
        head.append(&kit::row("Selected text and clipboard", None, true, &sw));
    }
    body.append(&head);

    // OAuth Connection section
    if plugin.has_flag(PLUGIN_FLAG_SIGN_IN)
        && let Ok(progress) = ctx.core.plugin_oauth_get(&plugin.id)
    {
        kit::add_divider(&body);
        let conn = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::ROW_SPACING as i32)
            .margin_start(css::CARD_PAD_H as i32)
            .margin_end(css::CARD_PAD_H as i32)
            .margin_top(css::CARD_PAD_V as i32)
            .margin_bottom(css::CARD_PAD_V as i32)
            .build();
        conn.append(
            &Label::builder()
                .label("CONNECTION")
                .xalign(0.0)
                .css_classes(["flash-settings-section-title"])
                .build(),
        );
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .build();
        let label = match progress.state {
            OAuthState::SignedIn => format!("Connected to {}", progress.provider_name),
            OAuthState::Starting
            | OAuthState::InBrowser
            | OAuthState::CodeShown
            | OAuthState::Finishing => {
                format!("Waiting for {} approval\u{2026}", progress.provider_name)
            }
            _ => format!("Sign in to {}", progress.provider_name),
        };
        row.append(&kit::note_muted(&label));
        row.append(&GtkBox::builder().hexpand(true).build());
        let ctx_o = ctx.clone();
        let err_o = set_error.clone();
        let pid = plugin.id.clone();
        if progress.state == OAuthState::SignedIn {
            row.append(&kit::button("Sign Out", move || {
                err_o(
                    ctx_o
                        .core
                        .plugin_oauth_sign_out(&pid)
                        .err()
                        .map(|e| e.to_string()),
                );
                ctx_o.rebuild_current_page();
            }));
        } else {
            row.append(&kit::primary_button("Sign In", move || {
                err_o(
                    ctx_o
                        .core
                        .plugin_oauth_sign_in(&pid)
                        .err()
                        .map(|e| e.to_string()),
                );
                ctx_o.rebuild_current_page();
            }));
        }
        conn.append(&row);
        if !progress.open_url.is_empty()
            && matches!(
                progress.state,
                OAuthState::InBrowser | OAuthState::CodeShown
            )
        {
            let url = progress.open_url.clone();
            conn.append(&kit::button("Open Browser", move || {
                actions::spawn_xdg_open_url(&url);
            }));
        }
        body.append(&conn);
    }

    // Plugin settings form (all 5 kinds)
    if let Ok(raw) = ctx.core.plugin_settings(&plugin.id) {
        let settings = decode_plugin_settings(&raw);
        if !settings.is_empty() {
            kit::add_divider(&body);
            let form_box = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::ROW_SPACING as i32)
                .margin_start(css::CARD_PAD_H as i32)
                .margin_end(css::CARD_PAD_H as i32)
                .margin_top(css::CARD_PAD_V as i32)
                .margin_bottom(css::CARD_PAD_V as i32)
                .build();
            form_box.append(
                &Label::builder()
                    .label("SETTINGS")
                    .xalign(0.0)
                    .css_classes(["flash-settings-section-title"])
                    .build(),
            );
            for setting in settings {
                form_box.append(&build_setting_row(ctx, &plugin.id, &setting, set_error));
            }
            body.append(&form_box);
        }
    }

    // Shortcuts & Aliases
    if let Ok(raw) = ctx.core.plugin_entries(&plugin.id) {
        let entries = decode_plugin_entries(&raw);
        if !entries.is_empty() {
            kit::add_divider(&body);
            let sc_box = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::ROW_SPACING as i32)
                .margin_start(css::CARD_PAD_H as i32)
                .margin_end(css::CARD_PAD_H as i32)
                .margin_top(css::CARD_PAD_V as i32)
                .margin_bottom(css::CARD_PAD_V as i32)
                .build();
            sc_box.append(
                &Label::builder()
                    .label("SHORTCUTS & ALIASES")
                    .xalign(0.0)
                    .css_classes(["flash-settings-section-title"])
                    .build(),
            );
            let mut alias_map: HashMap<String, Vec<String>> = HashMap::new();
            for (alias, key) in ctx.core.aliases().unwrap_or_default() {
                alias_map.entry(key).or_default().push(alias);
            }
            let hotkeys: HashMap<String, String> = ctx
                .core
                .hotkeys()
                .unwrap_or_default()
                .into_iter()
                .map(|(combo, key)| (key, combo))
                .collect();
            for entry in entries {
                let row = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(css::ROW_SPACING as i32)
                    .valign(Align::Center)
                    .build();
                let title_col = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .spacing(css::TINY_GAP as i32)
                    .hexpand(true)
                    .build();
                title_col.append(
                    &Label::builder()
                        .label(&entry.title)
                        .xalign(0.0)
                        .css_classes(["flash-settings-row-title"])
                        .build(),
                );
                if let Some(aliases) = alias_map.get(&entry.item_key)
                    && !aliases.is_empty()
                {
                    title_col.append(&kit::note_muted(&aliases.join(", ")));
                }
                row.append(&title_col);

                let ctx_a = ctx.clone();
                let err_a = set_error.clone();
                let key_a = entry.item_key.clone();
                let title_a = entry.title.clone();
                row.append(&kit::button("Aliases\u{2026}", move || {
                    show_alias_sheet(&ctx_a, &key_a, &title_a, err_a.clone());
                }));

                let current_hotkey = hotkeys.get(&entry.item_key).map(String::as_str);
                let ctx_h = ctx.clone();
                let err_h = set_error.clone();
                let key_h = entry.item_key.clone();
                row.append(&kit::recorder_pill(current_hotkey, true, move |combo| {
                    let res = match combo {
                        Some(c) => ctx_h.core.hotkey_set(&key_h, &c),
                        None => ctx_h.core.hotkey_remove(&key_h),
                    };
                    err_h(res.err().map(|e| e.to_string()));
                }));
                sc_box.append(&row);
            }
            body.append(&sc_box);
        }
    }

    // Plugin help section (compiled Markdown loaded off the GTK thread).
    let help_section = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        .visible(false)
        .build();
    kit::add_divider(&help_section);
    let help_inner = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .margin_start(css::CARD_PAD_H as i32)
        .margin_end(css::CARD_PAD_H as i32)
        .margin_top(css::CARD_PAD_V as i32)
        .margin_bottom(css::CARD_PAD_V as i32)
        .build();
    help_inner.append(
        &Label::builder()
            .label("HELP")
            .xalign(0.0)
            .css_classes(["flash-settings-section-title"])
            .build(),
    );
    let help_content = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(crate::tokens::page::BLOCK_GAP as i32)
        .hexpand(true)
        .build();
    help_inner.append(&help_content);
    help_section.append(&help_inner);
    body.append(&help_section);
    load_plugin_help(ctx, &plugin.id, &help_content, &help_section, selected_id);

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .overlay_scrolling(true)
        .vexpand(true)
        .child(&body)
        .build();
    card.append(&scroll);
    card.upcast()
}

fn build_setting_row(
    ctx: &Rc<SettingsContext>,
    plugin_id: &str,
    setting: &PluginSettingInfo,
    set_error: &Rc<dyn Fn(Option<String>)>,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::TINY_GAP as i32)
        .build();
    let title_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .build();
    title_row.append(
        &Label::builder()
            .label(&setting.title)
            .xalign(0.0)
            .css_classes(["flash-settings-row-title"])
            .build(),
    );
    if setting.flags & PLUGIN_SETTING_FLAG_REQUIRED != 0 {
        let missing = setting.flags & PLUGIN_SETTING_FLAG_MISSING != 0;
        let badge = Label::builder()
            .label(if missing {
                "Required"
            } else {
                "Required \u{2022} Set"
            })
            .css_classes(["flash-settings-badge"])
            .build();
        if missing {
            badge.add_css_class("danger");
        }
        title_row.append(&badge);
    }
    wrap.append(&title_row);

    let pid = plugin_id.to_owned();
    let key = setting.key.clone();
    match setting.kind {
        PluginSettingKind::Text => {
            let decoded = toml_frag::decode_string(&setting.value).unwrap_or_default();
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            let ed = kit::entry(&setting.placeholder, &decoded, 0);
            ed.set_hexpand(true);
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let ed_c = ed.clone();
            row.append(&ed);
            row.append(&kit::button("Save", move || {
                let frag = toml_frag::encode_string(&ed_c.text());
                err_c(
                    ctx_c
                        .core
                        .plugin_setting_set(&pid, &key, &frag)
                        .err()
                        .map(|e| e.to_string()),
                );
            }));
            wrap.append(&row);
        }
        PluginSettingKind::Secret => {
            let stored = setting.flags & PLUGIN_SETTING_FLAG_SECRET_PROVIDED != 0;
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            let pe = PasswordEntry::builder()
                .hexpand(true)
                .show_peek_icon(true)
                .placeholder_text(if stored {
                    "Stored in Keyring (enter new value to replace)"
                } else {
                    &setting.placeholder
                })
                .css_classes(["flash-settings-entry"])
                .build();
            row.append(&pe);
            let ctx_s = ctx.clone();
            let pid_s = pid.clone();
            let key_s = key.clone();
            let pe_s = pe.clone();
            let err_s = set_error.clone();
            row.append(&kit::button("Save", move || {
                let val = pe_s.text().to_string();
                if val.is_empty() {
                    return;
                }
                pe_s.set_text("");
                let (tx, rx) = std::sync::mpsc::channel();
                PluginSecretsBridge::save_secret(
                    Arc::clone(&ctx_s.core),
                    pid_s.clone(),
                    key_s.clone(),
                    val,
                    move |res| {
                        let _ = tx.send(res);
                    },
                );
                let err_cb = err_s.clone();
                let ctx_rb = ctx_s.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
                    match rx.try_recv() {
                        Ok(res) => {
                            err_cb(res.err());
                            ctx_rb.rebuild_current_page();
                            glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            glib::ControlFlow::Break
                        }
                    }
                });
            }));
            if stored {
                let ctx_cl = ctx.clone();
                let err_cl = set_error.clone();
                row.append(&kit::button("Clear", move || {
                    let (tx, rx) = std::sync::mpsc::channel();
                    PluginSecretsBridge::save_secret(
                        Arc::clone(&ctx_cl.core),
                        pid.clone(),
                        key.clone(),
                        String::new(),
                        move |res| {
                            let _ = tx.send(res);
                        },
                    );
                    let err_cb = err_cl.clone();
                    let ctx_rb = ctx_cl.clone();
                    glib::timeout_add_local(std::time::Duration::from_millis(30), move || match rx
                        .try_recv()
                    {
                        Ok(res) => {
                            err_cb(res.err());
                            ctx_rb.rebuild_current_page();
                            glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            glib::ControlFlow::Break
                        }
                    });
                }));
            }
            wrap.append(&row);
        }
        PluginSettingKind::Number => {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .build();
            let ed = kit::entry(&setting.placeholder, &setting.value, 0);
            ed.set_hexpand(true);
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let ed_c = ed.clone();
            row.append(&ed);
            row.append(&kit::button("Save", move || {
                let val = ed_c.text().trim().to_owned();
                err_c(
                    ctx_c
                        .core
                        .plugin_setting_set(&pid, &key, &val)
                        .err()
                        .map(|e| e.to_string()),
                );
            }));
            wrap.append(&row);
        }
        PluginSettingKind::Toggle => {
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let sw = kit::switch(setting.value == "true", move |on| {
                let frag = if on { "true" } else { "false" };
                err_c(
                    ctx_c
                        .core
                        .plugin_setting_set(&pid, &key, frag)
                        .err()
                        .map(|e| e.to_string()),
                );
            });
            wrap.append(&sw);
        }
        PluginSettingKind::Choice => {
            let cur = toml_frag::decode_string(&setting.value)
                .unwrap_or_else(|| setting.choices.first().cloned().unwrap_or_default());
            let opts: Vec<(String, String)> = setting
                .choices
                .iter()
                .map(|c| (c.clone(), c.clone()))
                .collect();
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            wrap.append(&kit::dropdown(&opts, &cur, move |val| {
                let frag = toml_frag::encode_string(&val);
                err_c(
                    ctx_c
                        .core
                        .plugin_setting_set(&pid, &key, &frag)
                        .err()
                        .map(|e| e.to_string()),
                );
            }));
        }
    }

    if !setting.description.is_empty() {
        wrap.append(&kit::note_muted(&setting.description));
    }
    if setting.flags & PLUGIN_SETTING_FLAG_STORED_INVALID != 0 {
        wrap.append(&kit::note_error(
            "The saved value isn't valid. Enter a new value to replace it.",
        ));
    }
    wrap
}
