//! Quicklinks page matching `QuicklinksPage.swift`.

use std::rc::Rc;

use flash_core::plugins::quicklinks::{Quicklink, QuicklinkInput};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;

const PRESETS: &[(&str, &str, &str)] = &[
    (
        "Google",
        "Search the web with Google",
        "https://www.google.com/search?q={query}",
    ),
    (
        "DuckDuckGo",
        "Search the web privately",
        "https://duckduckgo.com/?q={query}",
    ),
    (
        "GitHub",
        "Search repositories on GitHub",
        "https://github.com/search?q={query}",
    ),
    (
        "Wikipedia",
        "Look up an article on Wikipedia",
        "https://en.wikipedia.org/wiki/Special:Search?search={query}",
    ),
];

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

    // Your Quicklinks
    let (ql_sec, ql_card) = kit::section("Your Quicklinks");
    let links = ctx.core.quicklinks().unwrap_or_default();
    if links.is_empty() {
        let empty = GtkBox::builder()
            .css_classes(["flash-settings-row"])
            .build();
        empty.append(&kit::note_muted("No quicklinks yet."));
        ql_card.append(&empty);
    } else {
        for (idx, link) in links.iter().enumerate() {
            if idx > 0 {
                kit::add_divider(&ql_card);
            }
            let r = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::ROW_SPACING as i32)
                .valign(Align::Center)
                .css_classes(["flash-settings-row", "compact"])
                .build();
            let info = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(2)
                .hexpand(true)
                .build();
            info.append(
                &Label::builder()
                    .label(&link.name)
                    .xalign(0.0)
                    .css_classes(["flash-settings-row-title"])
                    .build(),
            );
            info.append(
                &Label::builder()
                    .label(&link.url_template)
                    .xalign(0.0)
                    .ellipsize(gtk4::pango::EllipsizeMode::End)
                    .css_classes(["flash-settings-row-desc"])
                    .build(),
            );
            if !link.tags.is_empty() {
                info.append(&kit::note_muted(&link.tags.replace('\n', ", ")));
            }
            r.append(&info);
            let ctx_e = ctx.clone();
            let link_e = link.clone();
            let err_e = set_error.clone();
            r.append(&kit::button("Edit", move || {
                show_quicklink_sheet(&ctx_e, Some(&link_e), err_e.clone());
            }));
            let ctx_r = ctx.clone();
            let id_r = link.id;
            let err_r = set_error.clone();
            r.append(&kit::button("Remove", move || {
                match ctx_r.core.quicklink_remove(id_r) {
                    Ok(()) => {
                        err_r(None);
                        ctx_r.rebuild_current_page();
                    }
                    Err(e) => err_r(Some(e.to_string())),
                }
            }));
            ql_card.append(&r);
        }
    }
    kit::add_divider(&ql_card);
    let add_bar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .halign(Align::Start)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    {
        let ctx_a = ctx.clone();
        let err_a = set_error.clone();
        add_bar.append(&kit::primary_button("Add", move || {
            show_quicklink_sheet(&ctx_a, None, err_a.clone());
        }));
    }
    ql_card.append(&add_bar);
    stack.append(&ql_sec);

    // Icons & Arguments
    let (opt_sec, opt_card) = kit::section("Icons & Arguments");
    {
        let fav = ctx.store.get_string("quicklinks.favicon_provider");
        let opts = vec![
            ("off".to_owned(), "Off".to_owned()),
            ("duckduckgo".to_owned(), "DuckDuckGo".to_owned()),
            ("google".to_owned(), "Google".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &fav, move |val| {
            err_c(
                ctx_c
                    .store
                    .set_string("quicklinks.favicon_provider", &val)
                    .err(),
            );
        });
        kit::card_row(
            &opt_card,
            "Website Icons",
            Some("Off never contacts any server"),
            true,
            &dd,
        );
    }
    {
        let pass = ctx.store.get_bool("quicklinks.pass_selected_text");
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let sw = kit::switch(pass, move |val| {
            err_c(
                ctx_c
                    .store
                    .set_bool("quicklinks.pass_selected_text", val)
                    .err(),
            );
        });
        kit::card_row(
            &opt_card,
            "Pass Selected Text",
            Some("Fill an empty first argument with the selected text"),
            true,
            &sw,
        );
    }
    stack.append(&opt_sec);

    // Presets
    let (pre_sec, pre_card) = kit::section("Presets");
    for &(name, summary, url) in PRESETS {
        let added = links.iter().any(|l| l.url_template == url);
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let btn = kit::button(
            if added { "Added" } else { "Add Preset" },
            move || match ctx_c.core.quicklink_add(name, url) {
                Ok(_) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e.to_string())),
            },
        );
        btn.set_sensitive(!added);
        kit::card_row(&pre_card, name, Some(summary), true, &btn);
    }
    stack.append(&pre_sec);
    stack.append(&error_slot);

    if let Some(t) = ctx.take_pending_target(crate::settings::SettingsPage::Quicklinks)
        && t.focus == crate::settings::SettingsFocus::EditQuicklink
        && let Some(item) = t.item
    {
        let raw_id = item.strip_prefix("quicklinks:").unwrap_or(&item);
        if let Ok(target_id) = raw_id.parse::<i64>()
            && let Some(found) = links.iter().find(|l| l.id == target_id).cloned()
        {
            let ctx_q = ctx.clone();
            let err_q = set_error.clone();
            gtk4::glib::idle_add_local_once(move || {
                show_quicklink_sheet(&ctx_q, Some(&found), err_q);
            });
        }
    }

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn show_quicklink_sheet(
    ctx: &Rc<SettingsContext>,
    existing: Option<&Quicklink>,
    on_err: Rc<dyn Fn(Option<String>)>,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .build();
    let name_ed = kit::entry("Name", existing.map_or("", |l| l.name.as_str()), 0);
    let url_ed = kit::entry(
        "https://example.com/search?q={query}",
        existing.map_or("", |l| l.url_template.as_str()),
        0,
    );
    let tags_init = existing
        .map(|l| l.tags.replace('\n', ", "))
        .unwrap_or_default();
    let tags_ed = kit::entry("Tags (comma-separated)", &tags_init, 0);
    let err_lbl = kit::note_error("");
    err_lbl.set_visible(false);

    body.append(&name_ed);
    body.append(&url_ed);
    body.append(&kit::note_muted(
        "Use {query} or {argument name=\"...\"} where input goes; URLs or file paths are supported.",
    ));
    body.append(&tags_ed);
    body.append(&err_lbl);

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .halign(Align::End)
        .build();
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));

    let existing_id = existing.map_or(0, |l| l.id);
    let open_with = existing.map_or_else(String::new, |l| l.open_with.clone());
    let opens_in = existing.map_or(0, |l| l.opens_in);
    let prefer_tab = existing.is_some_and(|l| l.prefer_existing_tab);
    let ctx_s = ctx.clone();
    let err_s = err_lbl.clone();
    footer.append(&kit::primary_button("Save", move || {
        let name = name_ed.text().trim().to_owned();
        let url = url_ed.text().trim().to_owned();
        let tags_lf = tags_ed
            .text()
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let input = QuicklinkInput {
            id: existing_id,
            name: &name,
            link: &url,
            open_with: &open_with,
            tags: &tags_lf,
            opens_in,
            prefer_existing_tab: prefer_tab,
        };
        match ctx_s.core.quicklink_put(&input) {
            Ok(_) => {
                on_err(None);
                ctx_s.sheets.dismiss();
                ctx_s.rebuild_current_page();
            }
            Err(e) => {
                err_s.set_label(&e.to_string());
                err_s.set_visible(true);
            }
        }
    }));
    body.append(&footer);

    let title = if existing.is_some() {
        "Edit Quicklink"
    } else {
        "Add Quicklink"
    };
    ctx.sheets.show(title, &body);
}
