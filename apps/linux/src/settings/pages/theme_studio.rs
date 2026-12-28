//! Settings > Theme Studio page matching `ThemeStudioPage.swift` and `ThemeStudioModel.swift`.
//! Create, edit, live-preview across all open windows, inspect WCAG 2.1 AA contrast, and
//! import/export `.flashtheme` v1 documents through `Core::studio_command_json`.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, FileDialog, Label, MenuButton, Orientation, Popover,
    Widget,
};
use serde_json::{Value as JsonValue, json};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::settings::pages::advanced::confirm_sheet;
use crate::theme::{self, StudioPalette};
use crate::tokens;

use super::theme_studio_editor::{build_contrast_card, build_editor_card, json_str, parse_hex_rgb};

/// `CustomThemeStore.swift`: `StudioMetrics` layout constants.
const SWATCH_PREVIEW_W: i32 = 44; // StudioMetrics.swatchPreviewWidth
const SWATCH_PREVIEW_H: i32 = 28; // StudioMetrics.swatchPreviewHeight
const SWATCH_PREVIEW_R: f64 = 6.0; // StudioMetrics.swatchPreviewRadius
const COMPACT_GAP: i32 = 6; // StudioMetrics.compactGap
const JSON_EDITOR_MIN_H: i32 = 140; // StudioMetrics.jsonEditorMinHeight

/// `ThemeStudioModel.swift`: default `.flashtheme` v1 draft swatches.
fn default_draft(id: &str, name: &str) -> JsonValue {
    json!({
        "format": "flash-theme",
        "version": 1,
        "id": id,
        "name": name,
        "author": "",
        "appearance": "dark",
        "glass": {
            "opacity": 0.78,
            "tint_alpha": 0.12,
            "blur_style": "regular",
        },
        "palette": {
            "surface": "#14161D",
            "surface_elevated": "#1D212C",
            "border": "#2E3446",
            "text_primary": "#F5F7FA",
            "text_secondary": "#B4BDD0",
            "accent": "#FF6363",
            "status_danger": "#FF5C5C",
            "status_success": "#4CD964",
            "status_warning": "#FFC145",
            "overrides": {},
        }
    })
}

#[derive(Clone)]
pub(super) struct ContrastCheck {
    pub(super) pair: String,
    pub(super) ratio: f64,
    pub(super) min_ratio: f64,
    pub(super) pass: bool,
    pub(super) advisory: bool,
}

#[derive(Clone, Default)]
pub(super) struct ContrastReport {
    pub(super) passes_aa: bool,
    pub(super) checks: Vec<ContrastCheck>,
}

#[derive(Clone)]
struct ThemeSummary {
    id: String,
    name: String,
    author: String,
    appearance: String,
    passes_aa: bool,
    document: JsonValue,
}

pub(super) struct StudioState {
    themes: Vec<ThemeSummary>,
    active_id: String,
    pub(super) live_preview: bool,
    pub(super) preview_active: bool,
    pub(super) draft: JsonValue,
    contrast: Option<ContrastReport>,
    pub(super) error: Option<String>,
    notice: Option<String>,
}

impl StudioState {
    fn load_from_core(
        ctx: &SettingsContext,
        prev_draft: Option<JsonValue>,
        keep_preview: bool,
    ) -> Self {
        let mut st = Self {
            themes: Vec::new(),
            active_id: String::new(),
            live_preview: true,
            preview_active: keep_preview,
            draft: prev_draft.unwrap_or_else(|| default_draft("custom-studio", "My Custom Theme")),
            contrast: None,
            error: None,
            notice: None,
        };
        if let Ok(raw) = ctx.core.studio_state_json()
            && let Ok(val) = serde_json::from_str::<JsonValue>(&raw)
            && let Some(t) = val.get("themes")
        {
            st.active_id = t
                .get("active_theme_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_owned();
            st.live_preview = t
                .get("live_preview")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            if let Some(arr) = t.get("themes").and_then(JsonValue::as_array) {
                st.themes = arr.iter().filter_map(parse_summary).collect();
            }
            if !keep_preview && let Some(active) = st.themes.iter().find(|s| s.id == st.active_id) {
                st.draft = active.document.clone();
            }
        }
        st.evaluate_preview(ctx, false);
        st
    }

    pub(super) fn evaluate_preview(&mut self, ctx: &SettingsContext, apply_live: bool) {
        let cmd = json!({ "op": "theme_preview", "theme": self.draft });
        match ctx.core.studio_command_json(&cmd.to_string()) {
            Ok(raw) => {
                if let Ok(val) = serde_json::from_str::<JsonValue>(&raw) {
                    self.contrast = val.get("contrast").and_then(parse_contrast);
                    if apply_live
                        && self.live_preview
                        && self.preview_active
                        && let Some(res) = val.get("resolved")
                        && let Some(studio) = StudioPalette::from_json(res)
                    {
                        theme::set_studio_preview(Some(studio));
                    }
                    self.error = None;
                }
            }
            Err(e) => {
                self.error = Some(e.to_string());
            }
        }
    }
}

thread_local! {
    pub(super) static DRAFT_CACHE: RefCell<Option<(JsonValue, bool)>> = const { RefCell::new(None) };
}

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let cached = DRAFT_CACHE.with(|c| c.borrow().clone());
    let (prev_draft, prev_preview) = match cached {
        Some((d, p)) => (Some(d), p),
        None => (None, false),
    };
    let state = Rc::new(RefCell::new(StudioState::load_from_core(
        ctx,
        prev_draft,
        prev_preview,
    )));

    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let notice_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let contrast_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let reset_preview_holder = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .build();

    let refresh_feedback: Rc<dyn Fn()> = {
        let st = state.clone();
        let err_s = error_slot.clone();
        let note_s = notice_slot.clone();
        let con_s = contrast_slot.clone();
        let reset_h = reset_preview_holder.clone();
        let ctx_c = ctx.clone();
        Rc::new(move || {
            let snap = st.borrow();
            clear_box(&err_s);
            if let Some(ref e) = snap.error {
                err_s.append(&kit::note_error(e));
            }
            clear_box(&note_s);
            if let Some(ref n) = snap.notice {
                note_s.append(&kit::note_muted(n));
            }
            clear_box(&con_s);
            if let Some(ref rep) = snap.contrast {
                con_s.append(&build_contrast_card(rep));
            }
            clear_box(&reset_h);
            if snap.preview_active {
                let ctx_r = ctx_c.clone();
                let st_r = st.clone();
                reset_h.append(&kit::button("Reset Preview", move || {
                    st_r.borrow_mut().preview_active = false;
                    DRAFT_CACHE.with(|c| {
                        if let Some((_, p)) = c.borrow_mut().as_mut() {
                            *p = false;
                        }
                    });
                    theme::clear_studio_preview();
                    ctx_r.rebuild_current_page();
                }));
            }
        })
    };

    let on_draft_edited: Rc<dyn Fn()> = {
        let ctx_c = ctx.clone();
        let st_c = state.clone();
        let rf = refresh_feedback.clone();
        Rc::new(move || {
            {
                let mut st = st_c.borrow_mut();
                if st.live_preview {
                    st.preview_active = true;
                }
                let draft = st.draft.clone();
                let prev = st.preview_active;
                DRAFT_CACHE.with(|c| *c.borrow_mut() = Some((draft, prev)));
                st.evaluate_preview(&ctx_c, true);
            }
            rf();
        })
    };

    // Card 1: Custom Themes (.flashtheme)
    stack.append(&build_library_card(ctx, &state, &refresh_feedback));

    // Card 2: Theme Editor
    stack.append(&build_editor_card(
        ctx,
        &state,
        &on_draft_edited,
        &refresh_feedback,
        &reset_preview_holder,
    ));

    // Card 3: WCAG 2.1 AA Contrast
    stack.append(&contrast_slot);
    stack.append(&error_slot);
    stack.append(&notice_slot);

    refresh_feedback();
    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}

fn build_library_card(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    refresh_feedback: &Rc<dyn Fn()>,
) -> GtkBox {
    let (sec, card) = kit::section("Custom Themes (.flashtheme)");
    let actions = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    {
        let ctx_n = ctx.clone();
        let st_n = state.clone();
        actions.append(&kit::button("New Theme", move || {
            let (existing_len, live, ids): (usize, bool, Vec<String>) = {
                let s = st_n.borrow();
                (
                    s.themes.len(),
                    s.live_preview,
                    s.themes.iter().map(|t| t.id.clone()).collect(),
                )
            };
            let mut suffix = existing_len + 1;
            let mut slug = format!("custom-theme-{suffix}");
            while ids.contains(&slug) {
                suffix += 1;
                slug = format!("custom-theme-{suffix}");
            }
            let draft = default_draft(&slug, &format!("Custom Theme {suffix}"));
            DRAFT_CACHE.with(|c| *c.borrow_mut() = Some((draft, live)));
            ctx_n.rebuild_current_page();
        }));
    }
    {
        let ctx_i = ctx.clone();
        let rf = refresh_feedback.clone();
        let st_i = state.clone();
        actions.append(&kit::button("Import File\u{2026}", move || {
            let dialog = FileDialog::builder().title("Import .flashtheme").build();
            let ctx_d = ctx_i.clone();
            let st_d = st_i.clone();
            let rf_d = rf.clone();
            dialog.open(Some(&ctx_i.window), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else { return };
                let Some(path) = file.path() else { return };
                match fs::read_to_string(&path) {
                    Ok(text) => import_theme_json(&ctx_d, &st_d, &text, &rf_d),
                    Err(e) => {
                        st_d.borrow_mut().error = Some(format!("Could not read theme file: {e}"));
                        rf_d();
                    }
                }
            });
        }));
    }
    {
        let ctx_p = ctx.clone();
        let st_p = state.clone();
        let rf = refresh_feedback.clone();
        actions.append(&kit::button("Paste JSON", move || {
            show_import_sheet(&ctx_p, &st_p, &rf);
        }));
    }

    let (active_id, themes) = {
        let s = state.borrow();
        (s.active_id.clone(), s.themes.clone())
    };
    let lib_sub = if active_id.is_empty() {
        "Using built-in Flash theme".to_owned()
    } else {
        format!("Active custom theme: {active_id}")
    };
    kit::card_row(&card, "Theme Library", Some(&lib_sub), true, &actions);

    if !active_id.is_empty() {
        let ctx_b = ctx.clone();
        let st_b = state.clone();
        let rf_b = refresh_feedback.clone();
        let btn = kit::button("Use Built-in", move || {
            activate_theme(&ctx_b, &st_b, "", &rf_b);
        });
        kit::card_row(
            &card,
            "Built-in Flash Theme",
            Some("Switch back to the theme selected in Settings > General"),
            true,
            &btn,
        );
    }

    if themes.is_empty() {
        let empty = GtkBox::builder()
            .css_classes(["flash-settings-row", "compact"])
            .build();
        empty.append(&kit::note_muted(
            "No custom themes yet. Edit the palette below and click Save & Activate, or import a .flashtheme file.",
        ));
        kit::add_divider(&card);
        card.append(&empty);
    } else {
        for summary in themes {
            let is_active = summary.id == active_id;
            let right = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(COMPACT_GAP)
                .valign(Align::Center)
                .build();
            right.append(&swatch_chip(&summary.document));
            right.append(&status_badge(
                if summary.passes_aa {
                    "WCAG AA"
                } else {
                    "Low AA"
                },
                summary.passes_aa,
                !summary.passes_aa,
            ));
            if is_active {
                right.append(&status_badge("Active", true, false));
            } else {
                let ctx_a = ctx.clone();
                let st_a = state.clone();
                let rf_a = refresh_feedback.clone();
                let id_a = summary.id.clone();
                right.append(&kit::button("Activate", move || {
                    activate_theme(&ctx_a, &st_a, &id_a, &rf_a);
                }));
            }
            {
                let ctx_e = ctx.clone();
                let st_e = state.clone();
                let doc_e = summary.document.clone();
                right.append(&kit::button("Edit", move || {
                    let live = st_e.borrow().live_preview;
                    DRAFT_CACHE.with(|c| *c.borrow_mut() = Some((doc_e.clone(), live)));
                    ctx_e.rebuild_current_page();
                }));
            }
            right.append(&theme_more_menu(ctx, state, &summary, refresh_feedback));

            let sub = if summary.author.is_empty() {
                format!("{} \u{00B7} {}", summary.id, titlecase(&summary.appearance))
            } else {
                format!(
                    "{} \u{00B7} {} \u{00B7} {}",
                    summary.id,
                    titlecase(&summary.appearance),
                    summary.author
                )
            };
            kit::card_row(&card, &summary.name, Some(&sub), true, &right);
        }
    }

    let foot = kit::note_muted(
        "Custom themes override semantic color roles and glass settings across every open Flash window immediately.",
    );
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    sec.append(&foot);
    sec
}

fn theme_more_menu(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    summary: &ThemeSummary,
    refresh_feedback: &Rc<dyn Fn()>,
) -> MenuButton {
    let pop = Popover::builder()
        .has_arrow(false)
        .css_classes(["flash-settings-popover"])
        .build();
    let list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .width_request(190)
        .build();

    let add_item = |label: &str, danger: bool, on_click: Box<dyn Fn()>| {
        let btn = Button::builder()
            .css_classes(if danger {
                vec!["flash-settings-menu-item", "danger"]
            } else {
                vec!["flash-settings-menu-item"]
            })
            .build();
        btn.set_child(Some(&Label::builder().label(label).xalign(0.0).build()));
        let pop_c = pop.clone();
        btn.connect_clicked(move |_| {
            pop_c.popdown();
            on_click();
        });
        list.append(&btn);
    };

    {
        let ctx_d = ctx.clone();
        let st_d = state.clone();
        let sum = summary.clone();
        add_item(
            "Duplicate",
            false,
            Box::new(move || {
                let (live, ids): (bool, Vec<String>) = {
                    let s = st_d.borrow();
                    (
                        s.live_preview,
                        s.themes.iter().map(|t| t.id.clone()).collect(),
                    )
                };
                let mut cand = format!("{}-copy", sum.id);
                let mut i = 2;
                while ids.contains(&cand) {
                    cand = format!("{}-copy-{i}", sum.id);
                    i += 1;
                }
                let mut copy = sum.document.clone();
                if let Some(o) = copy.as_object_mut() {
                    o.insert("id".to_owned(), json!(cand));
                    o.insert("name".to_owned(), json!(format!("{} Copy", sum.name)));
                }
                DRAFT_CACHE.with(|c| *c.borrow_mut() = Some((copy, live)));
                ctx_d.rebuild_current_page();
            }),
        );
    }
    {
        let ctx_x = ctx.clone();
        let st_x = state.clone();
        let rf_x = refresh_feedback.clone();
        let id = summary.id.clone();
        add_item(
            "Export .flashtheme File\u{2026}",
            false,
            Box::new(move || {
                if let Some((file_name, json_str)) = export_theme(&ctx_x, &st_x, &id, &rf_x) {
                    let dialog = FileDialog::builder()
                        .title("Export Theme")
                        .initial_name(&file_name)
                        .build();
                    let st_s = st_x.clone();
                    let rf_s = rf_x.clone();
                    dialog.save(Some(&ctx_x.window), gio::Cancellable::NONE, move |res| {
                        let Ok(file) = res else { return };
                        let Some(path) = file.path() else { return };
                        match fs::write(&path, &json_str) {
                            Ok(()) => {
                                st_s.borrow_mut().notice = Some(format!("Exported {file_name}"));
                                rf_s();
                            }
                            Err(e) => {
                                st_s.borrow_mut().error =
                                    Some(format!("Could not write theme file: {e}"));
                                rf_s();
                            }
                        }
                    });
                }
            }),
        );
    }
    {
        let ctx_c = ctx.clone();
        let st_c = state.clone();
        let rf_c = refresh_feedback.clone();
        let id = summary.id.clone();
        add_item(
            "Copy .flashtheme JSON",
            false,
            Box::new(move || {
                if let Some((file_name, json_str)) = export_theme(&ctx_c, &st_c, &id, &rf_c)
                    && let Some(display) = gdk::Display::default()
                {
                    display.clipboard().set_text(&json_str);
                    st_c.borrow_mut().notice =
                        Some(format!("Copied {file_name} JSON to clipboard"));
                    rf_c();
                }
            }),
        );
    }
    kit::add_divider(&list);
    {
        let ctx_rm = ctx.clone();
        let st_rm = state.clone();
        let rf_rm = refresh_feedback.clone();
        let id = summary.id.clone();
        let name = summary.name.clone();
        add_item(
            "Delete",
            true,
            Box::new(move || {
                let ctx_k = ctx_rm.clone();
                let st_k = st_rm.clone();
                let rf_k = rf_rm.clone();
                let id_k = id.clone();
                confirm_sheet(
                    &ctx_rm,
                    &format!("Delete theme \u{201C}{name}\u{201D}?"),
                    "The .flashtheme file will be removed from your data folder.",
                    "Delete",
                    move || {
                        let cmd = json!({ "op": "theme_delete", "id": id_k });
                        match ctx_k.core.studio_command_json(&cmd.to_string()) {
                            Ok(_) => {
                                if st_k.borrow().active_id == id_k {
                                    theme::apply_studio_active(None);
                                }
                                theme::clear_studio_preview();
                                DRAFT_CACHE.with(|c| *c.borrow_mut() = None);
                                ctx_k.sheets.dismiss();
                                ctx_k.rebuild_current_page();
                            }
                            Err(e) => {
                                st_k.borrow_mut().error = Some(e.to_string());
                                ctx_k.sheets.dismiss();
                                rf_k();
                            }
                        }
                    },
                );
            }),
        );
    }

    pop.set_child(Some(&list));
    MenuButton::builder()
        .label("More")
        .popover(&pop)
        .valign(Align::Center)
        .css_classes(["flash-settings-dropdown-btn", "pill"])
        .build()
}

fn swatch_chip(doc: &JsonValue) -> DrawingArea {
    let surf = parse_hex_rgb(json_str(doc, &["palette", "surface"])).unwrap_or(0x14161D);
    let acc = parse_hex_rgb(json_str(doc, &["palette", "accent"])).unwrap_or(0xFF6363);
    let txt = parse_hex_rgb(json_str(doc, &["palette", "text_primary"])).unwrap_or(0xF5F7FA);
    let border = parse_hex_rgb(json_str(doc, &["palette", "border"])).unwrap_or(0x2E3446);
    let area = DrawingArea::builder()
        .width_request(SWATCH_PREVIEW_W)
        .height_request(SWATCH_PREVIEW_H)
        .valign(Align::Center)
        .build();
    area.set_draw_func(move |_, cr, w, h| {
        crate::icons::rounded_path(
            cr,
            0.5,
            0.5,
            w as f64 - 1.0,
            h as f64 - 1.0,
            SWATCH_PREVIEW_R,
        );
        crate::icons::set_rgba(cr, surf, 1.0);
        let _ = cr.fill_preserve();
        crate::icons::set_rgba(cr, border, 1.0);
        cr.set_line_width(tokens::launcher::DIVIDER_WIDTH);
        let _ = cr.stroke();

        // OnboardingMetrics.dotSize (8 pt) scaled neatly inside 28 pt preview chip.
        let _ = cairo::LineCap::Round;
        crate::icons::circle_path(cr, 10.0, h as f64 - 9.0, 4.0);
        crate::icons::set_rgba(cr, acc, 1.0);
        let _ = cr.fill();
        crate::icons::circle_path(cr, 22.0, h as f64 - 9.0, 4.0);
        crate::icons::set_rgba(cr, txt, 1.0);
        let _ = cr.fill();
    });
    area
}

pub(super) fn status_badge(text: &str, ok: bool, warning: bool) -> Label {
    let tone = if ok {
        "success"
    } else if warning {
        "warning"
    } else {
        "danger"
    };
    Label::builder()
        .label(text)
        .valign(Align::Center)
        .css_classes(["flash-dict-pill-badge", tone])
        .build()
}

fn show_import_sheet(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    refresh_feedback: &Rc<dyn Fn()>,
) {
    let body = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SHEET_SPACING as i32)
        .build();
    body.append(&kit::note_muted(
        "Paste a .flashtheme v1 JSON document. Flash core validates every field and hex color before saving.",
    ));
    let (scroll, tv) = kit::multiline_entry("", JSON_EDITOR_MIN_H, 280);
    body.append(&scroll);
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

    let ctx_i = ctx.clone();
    let st_i = state.clone();
    let rf_i = refresh_feedback.clone();
    footer.append(&kit::primary_button("Import", move || {
        let buf = tv.buffer();
        let text = buf
            .text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            err_lbl.set_label("Paste a .flashtheme JSON document first.");
            err_lbl.set_visible(true);
            return;
        }
        let cmd = json!({ "op": "theme_import", "json": trimmed });
        match ctx_i.core.studio_command_json(&cmd.to_string()) {
            Ok(raw) => {
                if let Ok(val) = serde_json::from_str::<JsonValue>(&raw)
                    && let Some(doc) = val.get("theme").and_then(|t| t.get("document")).cloned()
                {
                    DRAFT_CACHE.with(|c| *c.borrow_mut() = Some((doc, false)));
                }
                ctx_i.sheets.dismiss();
                ctx_i.rebuild_current_page();
            }
            Err(e) => {
                err_lbl.set_label(&e.to_string());
                err_lbl.set_visible(true);
                st_i.borrow_mut().error = Some(e.to_string());
                rf_i();
            }
        }
    }));
    body.append(&footer);
    ctx.sheets.show("Import .flashtheme JSON", &body);
}

fn import_theme_json(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    raw_json: &str,
    refresh_feedback: &Rc<dyn Fn()>,
) {
    let cmd = json!({ "op": "theme_import", "json": raw_json.trim() });
    match ctx.core.studio_command_json(&cmd.to_string()) {
        Ok(raw) => {
            if let Ok(val) = serde_json::from_str::<JsonValue>(&raw)
                && let Some(doc) = val.get("theme").and_then(|t| t.get("document")).cloned()
            {
                DRAFT_CACHE.with(|c| *c.borrow_mut() = Some((doc, false)));
            }
            ctx.rebuild_current_page();
        }
        Err(e) => {
            state.borrow_mut().error = Some(e.to_string());
            refresh_feedback();
        }
    }
}

pub(super) fn save_draft(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    activate: bool,
    refresh_feedback: &Rc<dyn Fn()>,
) {
    let draft = state.borrow().draft.clone();
    let cmd = json!({ "op": "theme_save", "theme": draft });
    match ctx.core.studio_command_json(&cmd.to_string()) {
        Ok(raw) => {
            let saved_id = serde_json::from_str::<JsonValue>(&raw)
                .ok()
                .and_then(|v| v.get("theme")?.get("id")?.as_str().map(str::to_owned))
                .unwrap_or_else(|| json_str(&draft, &["id"]).to_owned());
            theme::clear_studio_preview();
            DRAFT_CACHE.with(|c| *c.borrow_mut() = None);
            if activate {
                activate_theme(ctx, state, &saved_id, refresh_feedback);
            } else {
                ctx.rebuild_current_page();
            }
        }
        Err(e) => {
            state.borrow_mut().error = Some(e.to_string());
            refresh_feedback();
        }
    }
}

fn activate_theme(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    id: &str,
    refresh_feedback: &Rc<dyn Fn()>,
) {
    let cmd = json!({ "op": "theme_activate", "id": id });
    match ctx.core.studio_command_json(&cmd.to_string()) {
        Ok(raw) => {
            theme::clear_studio_preview();
            let studio = serde_json::from_str::<JsonValue>(&raw)
                .ok()
                .and_then(|v| v.get("resolved").cloned())
                .and_then(|r| StudioPalette::from_json(&r));
            theme::apply_studio_active(studio);
            DRAFT_CACHE.with(|c| *c.borrow_mut() = None);
            ctx.rebuild_current_page();
        }
        Err(e) => {
            state.borrow_mut().error = Some(e.to_string());
            refresh_feedback();
        }
    }
}

fn export_theme(
    ctx: &SettingsContext,
    state: &Rc<RefCell<StudioState>>,
    id: &str,
    refresh_feedback: &Rc<dyn Fn()>,
) -> Option<(String, String)> {
    let cmd = json!({ "op": "theme_export", "id": id });
    match ctx.core.studio_command_json(&cmd.to_string()) {
        Ok(raw) => {
            let val = serde_json::from_str::<JsonValue>(&raw).ok()?;
            let file_name = val.get("file_name")?.as_str()?.to_owned();
            let json_str = val.get("json")?.as_str()?.to_owned();
            Some((file_name, json_str))
        }
        Err(e) => {
            state.borrow_mut().error = Some(e.to_string());
            refresh_feedback();
            None
        }
    }
}

fn parse_summary(v: &JsonValue) -> Option<ThemeSummary> {
    Some(ThemeSummary {
        id: v.get("id")?.as_str()?.to_owned(),
        name: v.get("name")?.as_str()?.to_owned(),
        author: v
            .get("author")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        appearance: v
            .get("appearance")
            .and_then(JsonValue::as_str)
            .unwrap_or("dark")
            .to_owned(),
        passes_aa: v
            .get("passes_aa")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        document: v.get("document")?.clone(),
    })
}

fn parse_contrast(v: &JsonValue) -> Option<ContrastReport> {
    let passes_aa = v.get("passes_aa").and_then(JsonValue::as_bool)?;
    let checks = v
        .get("checks")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    Some(ContrastCheck {
                        pair: c.get("pair")?.as_str()?.to_owned(),
                        ratio: c.get("ratio")?.as_f64()?,
                        min_ratio: c.get("min_ratio")?.as_f64()?,
                        pass: c.get("pass").and_then(JsonValue::as_bool).unwrap_or(false),
                        advisory: c
                            .get("advisory")
                            .and_then(JsonValue::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(ContrastReport { passes_aa, checks })
}

fn titlecase(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn clear_box(b: &GtkBox) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}
