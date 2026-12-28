//! Toolbar, sidebar, Markdown editor/preview, footer, and keyboard shortcuts for Notes & Tasks.

use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Image, Label, Orientation, PolicyType, ScrolledWindow,
    TextView,
};

use super::NotesState;
use super::css;
use super::glyphs;
use super::model::{self, EditorMode, NotesTab, PreviewBlock};
use super::view_tasks;
use crate::theme;

impl NotesState {
    pub fn refresh_view(self: &Rc<Self>) {
        clear_box(&self.toolbar_slot);
        clear_box(&self.banner_slot);
        clear_box(&self.body_slot);
        clear_box(&self.footer_slot);

        self.toolbar_slot.append(&self.build_toolbar());
        if let Some(msg) = self.status_message.borrow().as_ref() {
            self.banner_slot.append(&self.build_banner(msg));
            self.banner_slot.append(&view_tasks::hairline());
        }
        match self.active_tab.get() {
            NotesTab::Notes => self.body_slot.append(&self.build_notes_split()),
            NotesTab::Tasks => self.body_slot.append(&view_tasks::build_tasks_pane(self)),
        }
        self.footer_slot.append(&self.build_footer());
    }

    fn build_toolbar(self: &Rc<Self>) -> GtkBox {
        let p = theme::current_palette();
        let bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_S as i32)
            .valign(Align::Center)
            .css_classes(["flash-notes-toolbar"])
            .build();

        if self.active_tab.get() == NotesTab::Notes {
            let visible = self.is_sidebar_visible.get();
            let sb_btn = icon_btn(
                "sidebar",
                if visible {
                    p.text_primary
                } else {
                    p.text_secondary
                },
                visible,
                "Toggle Sidebar (Ctrl+\\)",
            );
            let st_c = self.clone();
            sb_btn.connect_clicked(move |_| {
                st_c.is_sidebar_visible.set(!st_c.is_sidebar_visible.get());
                st_c.refresh_view();
            });
            bar.append(&sb_btn);
        }

        // Tab switcher
        let switcher = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_XS as i32)
            .valign(Align::Center)
            .css_classes(["flash-notes-switcher"])
            .build();
        for &tab in NotesTab::ALL {
            let b = Button::builder()
                .label(tab.title())
                .css_classes(if tab == self.active_tab.get() {
                    vec!["flash-notes-tab", "active"]
                } else {
                    vec!["flash-notes-tab"]
                })
                .build();
            let st_c = self.clone();
            b.connect_clicked(move |_| {
                st_c.active_tab.set(tab);
                st_c.refresh_view();
            });
            switcher.append(&b);
        }
        bar.append(&switcher);
        bar.append(&GtkBox::builder().hexpand(true).build());

        if self.active_tab.get() == NotesTab::Notes {
            let new_btn = pill_btn("new", "New", false, "New Note (Ctrl+N)");
            {
                let st_c = self.clone();
                new_btn.connect_clicked(move |_| {
                    st_c.create_new_note_ref();
                    st_c.refresh_view();
                    if let Some(t) = st_c.title_entry.borrow().as_ref() {
                        t.grab_focus();
                    }
                });
            }
            bar.append(&new_btn);

            if self.selected_note_id.borrow().is_some() {
                let is_prev = self.editor_mode.get() == EditorMode::Preview;
                let prev_btn = pill_btn(
                    if is_prev { "pencil" } else { "eye" },
                    if is_prev { "Edit" } else { "Preview" },
                    is_prev,
                    "Toggle Preview (Ctrl+P)",
                );
                {
                    let st_c = self.clone();
                    prev_btn.connect_clicked(move |_| {
                        st_c.flush_autosave();
                        st_c.editor_mode.set(if is_prev {
                            EditorMode::Edit
                        } else {
                            EditorMode::Preview
                        });
                        st_c.refresh_view();
                    });
                }
                bar.append(&prev_btn);

                let exp_btn = pill_btn("export", "Export", false, "Export Markdown (Ctrl+Shift+E)");
                {
                    let st_c = self.clone();
                    exp_btn.connect_clicked(move |_| st_c.export_selected_note());
                }
                bar.append(&exp_btn);
            }
        }

        let hide = self.hide_when_sharing.get();
        let hide_btn = icon_btn(
            if hide { "eye-off" } else { "eye" },
            if hide {
                p.accent_text
            } else {
                p.text_secondary
            },
            hide,
            if hide {
                "Hidden While Screen Sharing: On"
            } else {
                "Hidden While Screen Sharing: Off"
            },
        );
        {
            let st_c = self.clone();
            hide_btn.connect_clicked(move |_| st_c.set_hide_when_sharing(!hide));
        }
        bar.append(&hide_btn);

        let pin = self.is_always_on_top.get();
        let pin_btn = icon_btn(
            if pin { "pin-fill" } else { "pin" },
            if pin { p.accent_text } else { p.text_secondary },
            pin,
            if pin {
                "Always on Top: On (Ctrl+Shift+T)"
            } else {
                "Always on Top: Off (Ctrl+Shift+T)"
            },
        );
        {
            let st_c = self.clone();
            pin_btn.connect_clicked(move |_| {
                st_c.is_always_on_top.set(!pin);
                st_c.refresh_view();
            });
        }
        bar.append(&pin_btn);

        bar
    }

    fn build_banner(self: &Rc<Self>, msg: &str) -> GtkBox {
        let p = theme::current_palette();
        let banner = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_S as i32)
            .css_classes(["flash-notes-status-banner"])
            .build();
        banner.append(
            &Label::builder()
                .label(msg)
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-notes-status-text"])
                .build(),
        );
        let close = Button::builder()
            .css_classes(["flash-notes-icon-btn"])
            .build();
        let img = Image::builder()
            .pixel_size(11)
            .width_request(11)
            .height_request(11)
            .build();
        if let Some(tex) = crate::settings::icons::ui_glyph_texture("x", p.text_tertiary, 1.0, 11) {
            img.set_paintable(Some(&tex));
        }
        close.set_child(Some(&img));
        let st_c = self.clone();
        close.connect_clicked(move |_| {
            *st_c.status_message.borrow_mut() = None;
            st_c.refresh_view();
        });
        banner.append(&close);
        banner
    }

    fn build_notes_split(self: &Rc<Self>) -> GtkBox {
        let split = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .hexpand(true)
            .vexpand(true)
            .build();
        if self.is_sidebar_visible.get() {
            split.append(&self.build_notes_sidebar());
            split.append(
                &GtkBox::builder()
                    .vexpand(true)
                    .width_request(1)
                    .css_classes(["flash-notes-vhairline"])
                    .build(),
            );
        }
        split.append(&self.build_editor_pane());
        split
    }

    fn build_notes_sidebar(self: &Rc<Self>) -> GtkBox {
        let p = theme::current_palette();
        let sb = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SPACE_S as i32)
            .width_request(css::SIDEBAR_WIDTH)
            .hexpand(false)
            .vexpand(true)
            .css_classes(["flash-notes-sidebar"])
            .build();

        let search_wrap = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_S as i32)
            .valign(Align::Center)
            .margin_top(css::SPACE_S as i32)
            .margin_start(css::SPACE_S as i32)
            .margin_end(css::SPACE_S as i32)
            .css_classes(["flash-notes-search-wrap"])
            .build();
        let s_img = Image::builder()
            .pixel_size(12)
            .width_request(12)
            .height_request(12)
            .build();
        if let Some(tex) =
            crate::settings::icons::ui_glyph_texture("search", p.text_tertiary, 1.0, 12)
        {
            s_img.set_paintable(Some(&tex));
        }
        let s_entry = Entry::builder()
            .placeholder_text("Search notes\u{2026} (Ctrl+F)")
            .text(&*self.search_query.borrow())
            .has_frame(false)
            .hexpand(true)
            .css_classes(["flash-notes-search-entry"])
            .build();
        {
            let st_c = self.clone();
            s_entry.connect_changed(move |e| {
                *st_c.search_query.borrow_mut() = e.text().to_string();
                let st_r = st_c.clone();
                glib::idle_add_local_once(move || st_r.rebuild_sidebar_list());
            });
        }
        search_wrap.append(&s_img);
        search_wrap.append(&s_entry);
        *self.search_entry.borrow_mut() = Some(s_entry);
        sb.append(&search_wrap);

        let list_holder = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SPACE_XS as i32)
            .margin_start(css::SPACE_S as i32)
            .margin_end(css::SPACE_S as i32)
            .margin_bottom(css::SPACE_S as i32)
            .build();
        populate_sidebar_list(self, &list_holder);
        *self.sidebar_list.borrow_mut() = Some(list_holder.clone());

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .css_classes(["flash-notes-scroll"])
            .child(&list_holder)
            .build();
        sb.append(&scroll);
        sb
    }

    /// Fills the note list anew and leaves the search field and the editor alone.
    pub(super) fn rebuild_sidebar_list(self: &Rc<Self>) {
        if let Some(holder) = self.sidebar_list.borrow().as_ref() {
            clear_box(holder);
            populate_sidebar_list(self, holder);
        }
    }

    fn build_editor_pane(self: &Rc<Self>) -> GtkBox {
        let p = theme::current_palette();
        let pane = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .build();

        if self.selected_note_id.borrow().is_none() {
            let empty = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::SPACE_M as i32)
                .halign(Align::Center)
                .valign(Align::Center)
                .vexpand(true)
                .build();
            empty.append(
                &Label::builder()
                    .label("Press Ctrl+N to start a new Markdown note")
                    .css_classes(["flash-notes-empty"])
                    .build(),
            );
            let btn = Button::builder()
                .label("New Note  Ctrl+N")
                .halign(Align::Center)
                .css_classes(["flash-notes-primary-btn"])
                .build();
            let st_c = self.clone();
            btn.connect_clicked(move |_| {
                st_c.create_new_note_ref();
                st_c.refresh_view();
            });
            empty.append(&btn);
            pane.append(&empty);
            return pane;
        }

        // Title bar
        let tbar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_S as i32)
            .valign(Align::Center)
            .css_classes(["flash-notes-titlebar"])
            .build();
        let t_entry = Entry::builder()
            .placeholder_text("Note title")
            .text(&*self.draft_title.borrow())
            .has_frame(false)
            .hexpand(true)
            .css_classes(["flash-notes-title-entry"])
            .build();
        {
            let st_c = self.clone();
            t_entry.connect_changed(move |e| {
                if st_c.suppress_signals.get() {
                    return;
                }
                *st_c.draft_title.borrow_mut() = e.text().to_string();
                st_c.schedule_autosave();
            });
        }
        tbar.append(&t_entry);
        *self.title_entry.borrow_mut() = Some(t_entry);

        let pinned = self.draft_pinned.get();
        let pin_btn = icon_btn(
            if pinned { "pin-fill" } else { "pin" },
            if pinned {
                p.accent_text
            } else {
                p.text_tertiary
            },
            false,
            if pinned {
                "Unpin Note (Ctrl+Shift+P)"
            } else {
                "Pin Note (Ctrl+Shift+P)"
            },
        );
        {
            let st_c = self.clone();
            pin_btn.connect_clicked(move |_| st_c.toggle_pin_selected_note());
        }
        tbar.append(&pin_btn);
        pane.append(&tbar);
        pane.append(&view_tasks::hairline());

        if self.editor_mode.get() == EditorMode::Edit {
            let tv = TextView::builder()
                .wrap_mode(gtk4::WrapMode::WordChar)
                .left_margin(css::EDITOR_PADDING as i32)
                .right_margin(css::EDITOR_PADDING as i32)
                .top_margin(css::SPACE_M as i32)
                .bottom_margin(css::SPACE_M as i32)
                .hexpand(true)
                .vexpand(true)
                .css_classes(["flash-notes-editor"])
                .build();
            self.suppress_signals.set(true);
            tv.buffer().set_text(&self.draft_body.borrow());
            self.suppress_signals.set(false);
            {
                let st_c = self.clone();
                tv.buffer().connect_changed(move |buf| {
                    if st_c.suppress_signals.get() {
                        return;
                    }
                    let (start, end) = buf.bounds();
                    *st_c.draft_body.borrow_mut() = buf.text(&start, &end, true).to_string();
                    st_c.schedule_autosave();
                });
            }
            let scroll = ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .vscrollbar_policy(PolicyType::Automatic)
                .overlay_scrolling(true)
                .hexpand(true)
                .vexpand(true)
                .css_classes(["flash-notes-scroll"])
                .child(&tv)
                .build();
            *self.editor_view.borrow_mut() = Some(tv);
            pane.append(&scroll);
        } else {
            let content = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(css::SPACE_S as i32)
                .hexpand(true)
                .css_classes(["flash-notes-preview-wrap"])
                .build();
            let blocks = model::parse_markdown_blocks(&self.draft_body.borrow());
            if blocks.is_empty() {
                content.append(
                    &Label::builder()
                        .label("Empty note \u{2014} press Ctrl+P to edit")
                        .xalign(0.0)
                        .css_classes(["flash-notes-empty"])
                        .build(),
                );
            } else {
                for b in blocks {
                    content.append(&render_preview_block(b));
                }
            }
            let capped = crate::settings::kit::capped_box(css::EDITOR_MAX_WIDTH, &content);
            let scroll = ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .vscrollbar_policy(PolicyType::Automatic)
                .overlay_scrolling(true)
                .hexpand(true)
                .vexpand(true)
                .css_classes(["flash-notes-scroll"])
                .child(&capped)
                .build();
            pane.append(&scroll);
        }

        pane
    }

    fn build_footer(&self) -> GtkBox {
        let bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_S as i32)
            .valign(Align::Center)
            .css_classes(["flash-notes-footer"])
            .build();
        if self.active_tab.get() == NotesTab::Notes && self.selected_note_id.borrow().is_some() {
            let dot = GtkBox::builder()
                .valign(Align::Center)
                .css_classes(if self.is_dirty.get() {
                    vec!["flash-notes-status-dot", "dirty"]
                } else {
                    vec!["flash-notes-status-dot"]
                })
                .build();
            let body = self.draft_body.borrow();
            let status = format!(
                "{} \u{00B7} {} words \u{00B7} {} chars",
                if self.is_dirty.get() {
                    "Saving\u{2026}"
                } else {
                    "Saved"
                },
                model::word_count(&body),
                model::char_count(&body),
            );
            let lbl = Label::builder()
                .label(status)
                .css_classes(["flash-notes-footer-text"])
                .build();
            bar.append(&dot);
            bar.append(&lbl);
            *self.footer_dot.borrow_mut() = Some(dot);
            *self.footer_status_lbl.borrow_mut() = Some(lbl);
        } else if self.active_tab.get() == NotesTab::Tasks {
            let (today, _) = model::today_and_tomorrow_iso();
            let count = model::filter_tasks(
                &self.tasks.borrow(),
                self.task_filter.get(),
                &today,
                self.move_checked_down.get(),
            )
            .len();
            bar.append(
                &Label::builder()
                    .label(format!("{count} tasks"))
                    .css_classes(["flash-notes-footer-text"])
                    .build(),
            );
        }
        bar.append(&GtkBox::builder().hexpand(true).build());
        let hint = if self.active_tab.get() == NotesTab::Notes {
            "Ctrl+N New  \u{00B7}  Ctrl+[] Switch  \u{00B7}  Ctrl+P Preview  \u{00B7}  Ctrl+\\ Zen  \u{00B7}  Ctrl+F Search  \u{00B7}  Ctrl+2 Tasks"
        } else {
            "Alt+\u{2191}\u{2193} Select  \u{00B7}  Ctrl+\u{21B5} Complete  \u{00B7}  Ctrl+\u{232B} Delete  \u{00B7}  Ctrl+Shift+[] Filter  \u{00B7}  Ctrl+1 Notes"
        };
        bar.append(
            &Label::builder()
                .label(hint)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-notes-footer-muted"])
                .build(),
        );
        bar
    }
}

fn populate_sidebar_list(state: &Rc<NotesState>, holder: &GtkBox) {
    let p = theme::current_palette();
    let notes = state.notes.borrow();
    let filtered = model::filter_notes(&notes, &state.search_query.borrow());
    if filtered.is_empty() {
        let empty = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SPACE_S as i32)
            .halign(Align::Center)
            .margin_top(css::SPACE_M as i32)
            .build();
        empty.append(
            &Label::builder()
                .label(if notes.is_empty() {
                    "No notes yet"
                } else {
                    "No matching notes"
                })
                .css_classes(["flash-notes-row-preview"])
                .build(),
        );
        holder.append(&empty);
        return;
    }

    let sel_id = state.selected_note_id.borrow().clone();
    for note in filtered {
        let is_sel = sel_id.as_deref() == Some(note.id.as_str());
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_XS as i32)
            .css_classes(if is_sel {
                vec!["flash-notes-row", "selected"]
            } else {
                vec!["flash-notes-row"]
            })
            .build();
        let hit = Button::builder()
            .hexpand(true)
            .css_classes(["flash-notes-row-hit"])
            .build();
        let col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SPACE_XS as i32)
            .hexpand(true)
            .build();
        let title_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::SPACE_XS as i32)
            .valign(Align::Center)
            .build();
        if note.pinned {
            let pin = Image::builder()
                .pixel_size(11)
                .width_request(11)
                .height_request(11)
                .build();
            if let Some(tex) = glyphs::glyph("pin-fill", p.accent_text, 1.0, 11) {
                pin.set_paintable(Some(&tex));
            }
            title_row.append(&pin);
        }
        let title = if note.title.is_empty() {
            "Untitled Note"
        } else {
            &note.title
        };
        title_row.append(
            &Label::builder()
                .label(title)
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-notes-row-title"])
                .build(),
        );
        col.append(&title_row);
        let preview = model::first_body_line(&note.body).unwrap_or("No additional text");
        col.append(
            &Label::builder()
                .label(preview)
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-notes-row-preview"])
                .build(),
        );
        hit.set_child(Some(&col));
        {
            let st_c = state.clone();
            let id = note.id.clone();
            hit.connect_clicked(move |_| {
                st_c.select_note(&id);
                st_c.refresh_view();
            });
        }
        row.append(&hit);
        holder.append(&row);
    }
}

fn render_preview_block(block: PreviewBlock) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SPACE_S as i32)
        .hexpand(true)
        .build();
    match block {
        PreviewBlock::Heading1(t) => wrap.append(&markup_lbl(&t, "flash-notes-md-h1")),
        PreviewBlock::Heading2(t) => wrap.append(&markup_lbl(&t, "flash-notes-md-h2")),
        PreviewBlock::Heading3(t) => wrap.append(&markup_lbl(&t, "flash-notes-md-h3")),
        PreviewBlock::Bullet(t) => {
            wrap.append(
                &Label::builder()
                    .label("\u{2022}")
                    .valign(Align::Start)
                    .css_classes(["flash-notes-md-body"])
                    .build(),
            );
            wrap.append(&markup_lbl(&t, "flash-notes-md-body"));
        }
        PreviewBlock::Quote(t) => {
            wrap.append(
                &GtkBox::builder()
                    .width_request(css::QUOTE_BAR_WIDTH)
                    .css_classes(["flash-notes-md-quote-bar"])
                    .build(),
            );
            wrap.append(&markup_lbl(&t, "flash-notes-md-quote"));
        }
        PreviewBlock::Code { text, .. } => {
            let lbl = Label::builder()
                .label(&text)
                .xalign(0.0)
                .wrap(true)
                .selectable(true)
                .hexpand(true)
                .css_classes(["flash-notes-md-code"])
                .build();
            wrap.append(&lbl);
        }
        PreviewBlock::Paragraph(t) => wrap.append(&markup_lbl(&t, "flash-notes-md-body")),
    }
    wrap
}

fn markup_lbl(text: &str, class: &str) -> Label {
    let lbl = Label::builder()
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .hexpand(true)
        .css_classes([class])
        .build();
    lbl.set_markup(&model::inline_pango_markup(text));
    lbl
}

fn icon_btn(name: &str, rgb: u32, active: bool, tip: &str) -> Button {
    let b = Button::builder()
        .tooltip_text(tip)
        .valign(Align::Center)
        .css_classes(if active {
            vec!["flash-notes-icon-btn", "active"]
        } else {
            vec!["flash-notes-icon-btn"]
        })
        .build();
    let img = Image::builder()
        .pixel_size(14)
        .width_request(14)
        .height_request(14)
        .build();
    if let Some(tex) = glyphs::glyph(name, rgb, 1.0, 14) {
        img.set_paintable(Some(&tex));
    }
    b.set_child(Some(&img));
    b
}

fn pill_btn(icon_name: &str, label: &str, active: bool, tip: &str) -> Button {
    let p = theme::current_palette();
    let b = Button::builder()
        .tooltip_text(tip)
        .valign(Align::Center)
        .css_classes(if active {
            vec!["flash-notes-pill", "active"]
        } else {
            vec!["flash-notes-pill"]
        })
        .build();
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SPACE_XS as i32)
        .valign(Align::Center)
        .build();
    let img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .build();
    if let Some(tex) = glyphs::glyph(
        icon_name,
        if active {
            p.text_primary
        } else {
            p.text_secondary
        },
        1.0,
        12,
    ) {
        img.set_paintable(Some(&tex));
    }
    row.append(&img);
    row.append(&Label::builder().label(label).build());
    b.set_child(Some(&row));
    b
}

fn clear_box(b: &GtkBox) {
    while let Some(child) = b.first_child() {
        b.remove(&child);
    }
}
