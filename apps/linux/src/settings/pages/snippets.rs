//! Snippets page matching `SnippetsPage.swift`.

use std::cell::RefCell;
use std::rc::Rc;

use flash_core::plugins::snippets::{Snippet, SnippetInput, SnippetRenderRequest};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, MenuButton, Orientation, Popover, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::settings::pages::advanced::confirm_sheet;
use crate::tokens;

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

    // Snippets list + search + add button. Typed expansion switches return once Linux input watching lands.
    let (list_sec, list_card) = kit::section("Your snippets");
    let query = Rc::new(RefCell::new(String::new()));
    let rows_box = GtkBox::builder().orientation(Orientation::Vertical).build();

    let render_list = {
        let ctx_c = ctx.clone();
        let rows_box = rows_box.clone();
        let query = query.clone();
        let err_c = set_error.clone();
        Rc::new(move || {
            while let Some(c) = rows_box.first_child() {
                rows_box.remove(&c);
            }
            let q = query.borrow().trim().to_ascii_lowercase();
            let snippets: Vec<Snippet> = ctx_c
                .core
                .snippets()
                .unwrap_or_default()
                .into_iter()
                .filter(|s| {
                    q.is_empty()
                        || s.name.to_ascii_lowercase().contains(&q)
                        || s.keyword.to_ascii_lowercase().contains(&q)
                        || s.text.to_ascii_lowercase().contains(&q)
                })
                .collect();

            if snippets.is_empty() {
                let empty = GtkBox::builder()
                    .css_classes(["flash-settings-row"])
                    .build();
                empty.append(&kit::note_muted("No snippets yet."));
                rows_box.append(&empty);
                return;
            }
            for (idx, snip) in snippets.iter().enumerate() {
                if idx > 0 {
                    kit::add_divider(&rows_box);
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
                        .label(&snip.name)
                        .xalign(0.0)
                        .css_classes(["flash-settings-row-title"])
                        .build(),
                );
                if snip.is_disabled {
                    info.append(&kit::note_error(
                        "Not expanding: keyword clashes with an older snippet",
                    ));
                }
                let first_line = snip.text.lines().next().unwrap_or("");
                let sub = if snip.tags.is_empty() {
                    first_line.to_owned()
                } else {
                    let tags_disp = snip.tags.replace('\n', ", ");
                    format!("{tags_disp} \u{00B7} {first_line}")
                };
                info.append(
                    &Label::builder()
                        .label(&sub)
                        .xalign(0.0)
                        .ellipsize(gtk4::pango::EllipsizeMode::End)
                        .css_classes(["flash-settings-row-desc"])
                        .build(),
                );
                r.append(&info);
                if !snip.keyword.is_empty() {
                    r.append(&kit::keycap_badge(&snip.keyword));
                }
                let ctx_e = ctx_c.clone();
                let snip_e = snip.clone();
                let err_e = err_c.clone();
                r.append(&kit::button("Edit", move || {
                    show_snippet_sheet(&ctx_e, Some(&snip_e), err_e.clone());
                }));
                let ctx_d = ctx_c.clone();
                let id_d = snip.id;
                let name_d = snip.name.clone();
                let err_d = err_c.clone();
                r.append(&kit::button("Delete", move || {
                    let ctx_k = ctx_d.clone();
                    let err_k = err_d.clone();
                    confirm_sheet(
                        &ctx_d,
                        &format!("Delete snippet \u{201C}{name_d}\u{201D}?"),
                        "This snippet will be removed permanently.",
                        "Delete",
                        move || match ctx_k.core.snippet_remove(id_d) {
                            Ok(()) => {
                                err_k(None);
                                ctx_k.sheets.dismiss();
                                ctx_k.rebuild_current_page();
                            }
                            Err(e) => err_k(Some(e.to_string())),
                        },
                    );
                }));
                rows_box.append(&r);
            }
        })
    };

    let toolbar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .css_classes(["flash-settings-row", "compact"])
        .build();
    {
        let q_cb = query.clone();
        let r_cb = render_list.clone();
        toolbar.append(&kit::search_field("Search snippets", "", move |t| {
            *q_cb.borrow_mut() = t;
            r_cb();
        }));
    }
    {
        let ctx_a = ctx.clone();
        let err_a = set_error.clone();
        toolbar.append(&kit::primary_button("Add", move || {
            show_snippet_sheet(&ctx_a, None, err_a.clone());
        }));
    }
    list_card.append(&toolbar);
    kit::add_divider(&list_card);
    list_card.append(&rows_box);
    render_list();
    stack.append(&list_sec);
    stack.append(&error_slot);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn show_snippet_sheet(
    ctx: &Rc<SettingsContext>,
    existing: Option<&Snippet>,
    on_err: Rc<dyn Fn(Option<String>)>,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::ROW_SPACING as i32)
        .build();
    let name_ed = kit::entry("Name", existing.map_or("", |s| s.name.as_str()), 0);
    let kw_ed = kit::entry(
        "Keyword (optional)",
        existing.map_or("", |s| s.keyword.as_str()),
        0,
    );
    let tags_init = existing
        .map(|s| s.tags.replace('\n', ", "))
        .unwrap_or_default();
    let tags_ed = kit::entry("Tags (comma-separated)", &tags_init, 0);
    let (scroll, text_view) = kit::multiline_entry(
        existing.map_or("", |s| s.text.as_str()),
        tokens::settings::EDITOR_MIN_HEIGHT as i32,
        tokens::settings::EDITOR_MAX_HEIGHT as i32,
    );
    let preview_lbl = kit::note_muted("");
    preview_lbl.set_visible(false);
    let err_lbl = kit::note_error("");
    err_lbl.set_visible(false);

    // Live template preview via `core.snippet_render`
    {
        let core_p = ctx.core.clone();
        let pv = preview_lbl.clone();
        text_view.buffer().connect_changed(move |buf| {
            let txt = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            if !txt.contains('{') {
                pv.set_visible(false);
                return;
            }
            let req = SnippetRenderRequest {
                flags: 0,
                utc_offset_s: crate::locale_feed::utc_offset_secs(),
                date_words: "",
                argument_values: None,
            };
            match core_p.snippet_render(&txt, &req) {
                Ok(rendered) => {
                    pv.set_label(&format!("Preview: {}", rendered.text));
                    pv.set_visible(true);
                }
                Err(_) => pv.set_visible(false),
            }
        });
    }

    body.append(&name_ed);
    body.append(&kw_ed);
    body.append(&kit::note_muted(
        "Leave empty to use this snippet from Search Snippets only.",
    ));
    body.append(&tags_ed);
    body.append(&scroll);
    body.append(&preview_lbl);
    body.append(&err_lbl);

    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .build();
    footer.append(&placeholder_menu(&text_view));
    footer.append(&GtkBox::builder().hexpand(true).build());
    let ctx_c = ctx.clone();
    footer.append(&kit::button("Cancel", move || ctx_c.sheets.dismiss()));

    let existing_id = existing.map_or(0, |s| s.id);
    let ctx_s = ctx.clone();
    let err_s = err_lbl.clone();
    footer.append(&kit::primary_button("Save", move || {
        let name = name_ed.text().trim().to_owned();
        let kw = kw_ed.text().trim().to_owned();
        let tags_lf = tags_ed
            .text()
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let buf = text_view.buffer();
        let text = buf
            .text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string();
        let input = SnippetInput {
            id: existing_id,
            name: &name,
            keyword: &kw,
            text: &text,
            tags: &tags_lf,
        };
        match ctx_s.core.snippet_put(&input) {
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
        "Edit Snippet"
    } else {
        "Add Snippet"
    };
    ctx.sheets.show(title, &body);
}

fn placeholder_menu(text_view: &gtk4::TextView) -> MenuButton {
    let pop = Popover::builder()
        .has_arrow(false)
        .css_classes(["flash-settings-popover"])
        .build();
    let list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .width_request(180)
        .build();
    for (title, snippet) in [
        ("Date", "{date}"),
        ("Time", "{time}"),
        ("Date & Time", "{datetime}"),
        ("Day of Week", "{day}"),
        ("Clipboard", "{clipboard}"),
        ("Cursor", "{cursor}"),
        ("UUID", "{uuid}"),
        ("Snippet", "{snippet name=\"\"}"),
        ("Argument", "{argument name=\"\"}"),
    ] {
        let btn = gtk4::Button::builder()
            .css_classes(["flash-settings-menu-item"])
            .build();
        btn.set_child(Some(&Label::builder().label(title).xalign(0.0).build()));
        let tv = text_view.clone();
        let pop_c = pop.clone();
        btn.connect_clicked(move |_| {
            tv.buffer().insert_at_cursor(snippet);
            pop_c.popdown();
        });
        list.append(&btn);
    }
    pop.set_child(Some(&list));
    MenuButton::builder()
        .label("Insert Placeholder")
        .popover(&pop)
        .css_classes(["flash-settings-dropdown-btn", "pill"])
        .build()
}
