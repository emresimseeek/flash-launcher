//! Shortcuts page matching `StitchShortcutsTab` in `StitchSettingsTabs.swift`.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Image, Label, Orientation, PolicyType, ScrolledWindow, Widget,
};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::icons;
use crate::settings::kit;
use crate::settings::lists;
use crate::theme;

#[derive(Clone)]
struct ShortcutRowData {
    key: String,
    title: String,
    aliases: Vec<String>,
    hotkey: Option<String>,
}

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .vexpand(true)
        .build();

    let query = Rc::new(RefCell::new(String::new()));
    let scope = Rc::new(RefCell::new("all".to_owned()));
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

    let list_body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        .hexpand(true)
        .build();

    let pending_recorder: Rc<RefCell<Option<(String, Button)>>> = Rc::new(RefCell::new(None));
    let pending_hotkey_key: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let render_rows = {
        let ctx_c = ctx.clone();
        let list_body = list_body.clone();
        let query = query.clone();
        let scope = scope.clone();
        let err_c = set_error.clone();
        let pending_recorder = pending_recorder.clone();
        let pending_hotkey_key = pending_hotkey_key.clone();
        Rc::new(move || {
            pending_recorder.borrow_mut().take();
            while let Some(c) = list_body.first_child() {
                list_body.remove(&c);
            }
            let q = query.borrow().trim().to_ascii_lowercase();
            let active_scope = scope.borrow().clone();
            let all_rows = collect_rows(&ctx_c);
            let palette = theme::current_palette();
            let mut count = 0usize;

            if q.is_empty() && active_scope != "aliases" {
                let launcher_combo = ctx_c.store.get_string("commands.launcher_hotkey");
                let ctx_l = ctx_c.clone();
                let err_l = err_c.clone();
                let rec = kit::recorder_pill(Some(&launcher_combo), false, move |next| {
                    if let Some(c) = next {
                        if let Some(conflict) = crate::hotkeys::check_live_conflict(&c) {
                            err_l(Some(conflict));
                            return;
                        }
                        err_l(ctx_l.store.set_string("commands.launcher_hotkey", &c).err());
                    }
                });
                let row = build_table_row(
                    "Open Flash",
                    None,
                    palette.text_primary,
                    None,
                    true,
                    palette.dark,
                    &rec,
                );
                list_body.append(&row);
                count += 1;
            }

            for item in all_rows {
                if active_scope == "global" && item.hotkey.as_deref().unwrap_or("").is_empty() {
                    continue;
                }
                if active_scope == "aliases" && item.aliases.is_empty() {
                    continue;
                }
                if !q.is_empty() {
                    let hit = item.title.to_ascii_lowercase().contains(&q)
                        || item
                            .aliases
                            .iter()
                            .any(|a| a.to_ascii_lowercase().contains(&q))
                        || item
                            .hotkey
                            .as_deref()
                            .is_some_and(|h| h.to_ascii_lowercase().contains(&q));
                    if !hit {
                        continue;
                    }
                }
                if count > 0 {
                    kit::add_divider(&list_body);
                }

                let alias_btn = Button::builder()
                    .css_classes(["flash-settings-text-btn"])
                    .halign(Align::Center)
                    .valign(Align::Center)
                    .build();
                if let Some(first) = item.aliases.first() {
                    alias_btn.set_child(Some(&kit::keycap_badge(first)));
                } else {
                    alias_btn.set_child(Some(&kit::note_muted("\u{2014}")));
                }
                {
                    let ctx_a = ctx_c.clone();
                    let key_a = item.key.clone();
                    let title_a = item.title.clone();
                    let err_a = err_c.clone();
                    alias_btn.connect_clicked(move |_| {
                        show_alias_sheet(&ctx_a, &key_a, &title_a, err_a.clone());
                    });
                }

                let ctx_h = ctx_c.clone();
                let key_h = item.key.clone();
                let err_h = err_c.clone();
                let rec = kit::recorder_pill(item.hotkey.as_deref(), true, move |next| {
                    let res = match next {
                        Some(combo) => {
                            if let Some(conflict) = crate::hotkeys::check_live_conflict(&combo) {
                                err_h(Some(conflict));
                                return;
                            }
                            ctx_h
                                .core
                                .hotkey_set(&key_h, &combo)
                                .map_err(|e| e.to_string())
                        }
                        None => ctx_h.core.hotkey_remove(&key_h).map_err(|e| e.to_string()),
                    };
                    err_h(res.err());
                });
                if pending_hotkey_key.borrow().as_deref() == Some(item.key.as_str())
                    && let Some(btn) = rec.first_child().and_then(|w| w.downcast::<Button>().ok())
                {
                    *pending_recorder.borrow_mut() = Some((item.key.clone(), btn));
                }

                list_body.append(&build_table_row(
                    &item.title,
                    Some(alias_btn),
                    palette.text_primary,
                    Some(&item.key),
                    false,
                    palette.dark,
                    &rec,
                ));
                count += 1;
            }

            if count == 0 {
                let empty = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .halign(Align::Center)
                    .css_classes(["flash-settings-row"])
                    .build();
                empty.append(&kit::note_muted("No matching commands."));
                list_body.append(&empty);
            }
        })
    };

    // Toolbar: Search + Segmented Filter
    let toolbar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::FIELD_PAD_H as i32)
        .hexpand(true)
        .build();
    {
        let query_cb = query.clone();
        let render_cb = render_rows.clone();
        let search = kit::search_field(
            "Search commands, aliases, or hotkeys\u{2026}",
            "",
            move |text| {
                *query_cb.borrow_mut() = text;
                render_cb();
            },
        );
        toolbar.append(&search);
    }
    {
        let scope_cb = scope.clone();
        let render_cb = render_rows.clone();
        let seg = kit::segmented_control(
            &[("all", "All"), ("global", "Global"), ("aliases", "Aliases")],
            "all",
            move |val| {
                *scope_cb.borrow_mut() = val;
                render_cb();
            },
        );
        toolbar.append(&seg);
    }
    root.append(&toolbar);

    // Table card with fixed column header and scrollable rows
    let table_card = kit::card();
    table_card.set_vexpand(true);
    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .css_classes(["flash-settings-card-header"])
        .build();
    header.append(
        &Label::builder()
            .label("Command")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-settings-col-header"])
            .build(),
    );
    header.append(
        &Label::builder()
            .label("Alias")
            .width_request(css::SHORTCUT_ALIAS_COL)
            .xalign(0.5)
            .css_classes(["flash-settings-col-header"])
            .build(),
    );
    header.append(
        &Label::builder()
            .label("Hotkey")
            .width_request(css::SHORTCUT_HOTKEY_COL)
            .xalign(1.0)
            .css_classes(["flash-settings-col-header"])
            .build(),
    );
    table_card.append(&header);
    kit::add_divider(&table_card);

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .propagate_natural_width(false)
        .overlay_scrolling(true)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-settings-scroll"])
        .child(&list_body)
        .build();
    table_card.append(&scroll);
    root.append(&table_card);
    if matches!(
        crate::hotkeys::current_status(),
        crate::hotkeys::HotkeyStatus::PortalUnavailable
    ) {
        root.append(&kit::note_muted(crate::hotkeys::PORTAL_UNAVAILABLE_MSG));
    }
    let conflicts = crate::hotkeys::current_conflicts();
    if !conflicts.is_empty() {
        let summary = conflicts
            .values()
            .next()
            .cloned()
            .unwrap_or_else(|| "Some shortcuts conflict with Hyprland binds.".to_owned());
        set_error(Some(format!(
            "{} shortcut conflict(s): {summary}",
            conflicts.len()
        )));
    }
    root.append(&error_slot);

    let target = ctx.take_pending_target(crate::settings::SettingsPage::Shortcuts);
    if let Some(ref t) = target
        && t.focus == crate::settings::SettingsFocus::Hotkey
        && let Some(ref key) = t.item
    {
        *pending_hotkey_key.borrow_mut() = Some(key.clone());
    }
    render_rows();
    if let Some(t) = target
        && let Some(key) = t.item
    {
        match t.focus {
            crate::settings::SettingsFocus::Alias => {
                let titles = ctx.item_titles();
                let title = titles.get(&key).cloned().unwrap_or_else(|| {
                    key.rsplit_once(':')
                        .map_or(key.as_str(), |(_, s)| s)
                        .to_owned()
                });
                let ctx_a = ctx.clone();
                let err_a = set_error.clone();
                gtk4::glib::idle_add_local_once(move || {
                    show_alias_sheet(&ctx_a, &key, &title, err_a);
                });
            }
            crate::settings::SettingsFocus::Hotkey => {
                if let Some((_, btn)) = pending_recorder.borrow_mut().take() {
                    gtk4::glib::idle_add_local_once(move || {
                        btn.grab_focus();
                        btn.emit_clicked();
                    });
                }
            }
            _ => {}
        }
    }

    let pad = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-settings-content"])
        .build();
    let holder = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .vexpand(true)
        .halign(Align::Center)
        .build();
    holder.append(&kit::capped_box(css::SHORTCUTS_MAX_WIDTH, &root));
    pad.append(&holder);
    pad.upcast()
}

fn collect_rows(ctx: &SettingsContext) -> Vec<ShortcutRowData> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let mut alias_map: HashMap<String, Vec<String>> = HashMap::new();
    for (alias, key) in ctx.core.aliases().unwrap_or_default() {
        alias_map.entry(key).or_default().push(alias);
    }
    let mut hotkey_map: HashMap<String, String> = HashMap::new();
    for (combo, key) in ctx.core.hotkeys().unwrap_or_default() {
        hotkey_map.insert(key, combo);
    }

    if let Ok(bytes) = ctx.core.command_list() {
        for cmd in lists::decode_commands(&bytes) {
            seen.insert(cmd.item_key.clone());
            rows.push(ShortcutRowData {
                aliases: alias_map.remove(&cmd.item_key).unwrap_or_default(),
                hotkey: hotkey_map.remove(&cmd.item_key),
                key: cmd.item_key,
                title: cmd.title,
            });
        }
    }
    for ql in ctx.core.quicklinks().unwrap_or_default() {
        let key = format!("quicklinks:{}", ql.id);
        seen.insert(key.clone());
        rows.push(ShortcutRowData {
            aliases: alias_map.remove(&key).unwrap_or_default(),
            hotkey: hotkey_map.remove(&key),
            key,
            title: ql.name,
        });
    }
    let mut extras: BTreeSet<String> = alias_map.keys().chain(hotkey_map.keys()).cloned().collect();
    extras.retain(|k| !seen.contains(k));
    for key in extras {
        rows.push(ShortcutRowData {
            aliases: alias_map.remove(&key).unwrap_or_default(),
            hotkey: hotkey_map.remove(&key),
            title: key.clone(),
            key,
        });
    }
    rows
}

fn build_table_row(
    title: &str,
    alias_widget: Option<Button>,
    glyph_rgb: u32,
    item_key: Option<&str>,
    is_brand: bool,
    dark: bool,
    hotkey_widget: &GtkBox,
) -> GtkBox {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::CARD_GAP as i32)
        .valign(Align::Center)
        .hexpand(true)
        .css_classes(["flash-settings-row", "compact"])
        .build();

    let left = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::FIELD_PAD_H as i32)
        .hexpand(true)
        .halign(Align::Fill)
        .valign(Align::Center)
        .build();
    if is_brand {
        let img = Image::builder()
            .pixel_size(css::ROW_ICON_BOX)
            .width_request(css::ROW_ICON_BOX)
            .height_request(css::ROW_ICON_BOX)
            .halign(Align::Start)
            .valign(Align::Center)
            .build();
        if let Some(tex) = icons::brand_icon_texture(dark, css::ROW_ICON_BOX) {
            img.set_paintable(Some(&tex));
        }
        left.append(&img);
    } else {
        let icon_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .width_request(css::ROW_ICON_BOX)
            .height_request(css::ROW_ICON_BOX)
            .halign(Align::Start)
            .valign(Align::Center)
            .hexpand(false)
            .css_classes(["flash-settings-icon-box"])
            .build();
        let img = Image::builder()
            .pixel_size(12)
            .width_request(12)
            .height_request(12)
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(true)
            .build();
        let tex = item_key
            .and_then(|k| icons::command_symbol_texture(k, glyph_rgb, 12))
            .or_else(|| icons::ui_glyph_texture("command", glyph_rgb, 0.9, 12));
        if let Some(tex) = tex {
            img.set_paintable(Some(&tex));
        }
        icon_box.append(&img);
        left.append(&icon_box);
    }
    left.append(
        &Label::builder()
            .label(title)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .css_classes(["flash-settings-row-title"])
            .build(),
    );
    row.append(&left);

    let alias_col = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .width_request(css::SHORTCUT_ALIAS_COL)
        .halign(Align::Center)
        .valign(Align::Center)
        .hexpand(false)
        .build();
    if let Some(w) = alias_widget {
        w.set_hexpand(true);
        w.set_halign(Align::Center);
        alias_col.append(&w);
    } else {
        let dash = kit::note_muted("\u{2014}");
        dash.set_hexpand(true);
        dash.set_halign(Align::Center);
        alias_col.append(&dash);
    }
    row.append(&alias_col);

    let hk_col = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .width_request(css::SHORTCUT_HOTKEY_COL)
        .halign(Align::End)
        .valign(Align::Center)
        .hexpand(false)
        .build();
    let inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .halign(Align::End)
        .build();
    inner.append(hotkey_widget);
    hk_col.append(&inner);
    row.append(&hk_col);
    row
}

pub(super) fn show_alias_sheet(
    ctx: &Rc<SettingsContext>,
    item_key: &str,
    title: &str,
    on_err: Rc<dyn Fn(Option<String>)>,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();

    let aliases_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .build();
    let err_lbl = kit::note_error("");
    err_lbl.set_visible(false);

    let reload_aliases = {
        let ctx_c = ctx.clone();
        let key_c = item_key.to_owned();
        let aliases_box = aliases_box.clone();
        let err_reload = err_lbl.clone();
        Rc::new(move || {
            while let Some(c) = aliases_box.first_child() {
                aliases_box.remove(&c);
            }
            let list: Vec<String> = ctx_c
                .core
                .aliases()
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, k)| k == &key_c)
                .map(|(a, _)| a)
                .collect();
            if list.is_empty() {
                aliases_box.append(&kit::note_muted("No aliases yet."));
                return;
            }
            for alias in list {
                let r = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(css::ROW_SPACING as i32)
                    .build();
                r.append(
                    &Label::builder()
                        .label(&alias)
                        .xalign(0.0)
                        .hexpand(true)
                        .css_classes(["flash-settings-row-title"])
                        .build(),
                );
                let ctx_r = ctx_c.clone();
                let alias_r = alias.clone();
                let err_r = err_reload.clone();
                let btn = kit::button("Remove", move || match ctx_r.core.alias_remove(&alias_r) {
                    Ok(()) => {
                        err_r.set_visible(false);
                        ctx_r.rebuild_current_page();
                    }
                    Err(e) => {
                        err_r.set_label(&e.to_string());
                        err_r.set_visible(true);
                    }
                });
                r.append(&btn);
                aliases_box.append(&r);
            }
        })
    };
    reload_aliases();
    body.append(&aliases_box);

    let add_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .build();
    let ed = kit::entry("New alias", "", 0);
    ed.set_hexpand(true);
    let add_btn = {
        let ctx_c = ctx.clone();
        let key_c = item_key.to_owned();
        let ed_c = ed.clone();
        let err_c = err_lbl.clone();
        let on_err_c = on_err.clone();
        kit::button("Add", move || {
            let val = ed_c.text().trim().to_owned();
            if val.is_empty() {
                return;
            }
            match ctx_c.core.alias_add(&key_c, &val) {
                Ok(()) => {
                    ed_c.set_text("");
                    err_c.set_visible(false);
                    on_err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => {
                    err_c.set_label(&e.to_string());
                    err_c.set_visible(true);
                }
            }
        })
    };
    add_row.append(&ed);
    add_row.append(&add_btn);
    body.append(&add_row);
    body.append(&err_lbl);

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .halign(Align::End)
        .build();
    let ctx_d = ctx.clone();
    footer.append(&kit::primary_button("Done", move || ctx_d.sheets.dismiss()));
    body.append(&footer);

    ctx.sheets.show(&format!("Aliases for {title}"), &body);
}
