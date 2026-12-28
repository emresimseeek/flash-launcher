//! Theme Studio editor card, color swatch picker, WCAG 2.1 AA contrast inspector,
//! and shared JSON / hex-color helpers for `theme_studio.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, ColorDialog, DrawingArea, Orientation};
use serde_json::{Value as JsonValue, json};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;
use crate::theme;
use crate::tokens;

use super::theme_studio::{ContrastReport, DRAFT_CACHE, StudioState, save_draft, status_badge};

/// `CustomThemeStore.swift`: `StudioMetrics` layout constants.
const HEX_FIELD_W: i32 = 92; // StudioMetrics.hexFieldWidth
const COLOR_DOT_SZ: i32 = 22; // compact swatch trigger next to hex field

pub(super) fn build_editor_card(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    on_edited: &Rc<dyn Fn()>,
    refresh_feedback: &Rc<dyn Fn()>,
    reset_preview_holder: &GtkBox,
) -> GtkBox {
    let (sec, card) = kit::section("Theme Editor");
    let draft = state.borrow().draft.clone();

    // Name, Slug ID, Author
    {
        let ed = kit::entry(
            "My Custom Theme",
            json_str(&draft, &["name"]),
            css::ROW_FIELD_WIDTH as i32,
        );
        let st = state.clone();
        let edit_cb = on_edited.clone();
        ed.connect_changed(move |e| {
            set_json_str(&mut st.borrow_mut().draft, &["name"], &e.text());
            edit_cb();
        });
        kit::card_row(
            &card,
            "Name",
            Some("Display name shown in Theme Studio"),
            true,
            &ed,
        );
    }
    {
        let ed = kit::entry(
            "custom-studio",
            json_str(&draft, &["id"]),
            css::ROW_FIELD_WIDTH as i32,
        );
        let st = state.clone();
        let edit_cb = on_edited.clone();
        ed.connect_changed(move |e| {
            set_json_str(
                &mut st.borrow_mut().draft,
                &["id"],
                &e.text().to_ascii_lowercase(),
            );
            edit_cb();
        });
        kit::card_row(
            &card,
            "Slug ID",
            Some("Lowercase filename id ([a-z0-9_-])"),
            true,
            &ed,
        );
    }
    {
        let ed = kit::entry(
            "Optional",
            json_str(&draft, &["author"]),
            css::ROW_FIELD_WIDTH as i32,
        );
        let st = state.clone();
        let edit_cb = on_edited.clone();
        ed.connect_changed(move |e| {
            set_json_str(&mut st.borrow_mut().draft, &["author"], &e.text());
            edit_cb();
        });
        kit::card_row(
            &card,
            "Author",
            Some("Optional creator credit embedded in .flashtheme"),
            true,
            &ed,
        );
    }
    {
        let cur = json_str(&draft, &["appearance"]);
        let st = state.clone();
        let edit_cb = on_edited.clone();
        let seg =
            kit::segmented_control(&[("dark", "Dark"), ("light", "Light")], cur, move |val| {
                set_json_str(&mut st.borrow_mut().draft, &["appearance"], &val);
                edit_cb();
            });
        kit::card_row(
            &card,
            "Appearance",
            Some("Base light or dark polarity for derived tones"),
            true,
            &seg,
        );
    }

    // 6 core palette swatches
    for (title, sub, key) in [
        (
            "Surface",
            "Primary launcher and window background",
            "surface",
        ),
        (
            "Elevated Surface",
            "Popovers, cards, and elevated containers",
            "surface_elevated",
        ),
        ("Border", "Control outlines and hairline dividers", "border"),
        (
            "Primary Text",
            "Titles, inputs, and main foreground ink",
            "text_primary",
        ),
        (
            "Secondary Text",
            "Subtitles, hints, and muted captions",
            "text_secondary",
        ),
        (
            "Accent",
            "Active toggles, selection tints, and primary links",
            "accent",
        ),
    ] {
        let cur_hex = json_str(&draft, &["palette", key]).to_owned();
        let row_ctrl = color_swatch_control(ctx, state, key, &cur_hex, on_edited);
        kit::card_row(&card, title, Some(sub), true, &row_ctrl);
    }

    // Glass Opacity (20%..95%)
    {
        let cur_pct = (json_f64(&draft, &["glass", "opacity"], 0.78) * 100.0).round();
        let st = state.clone();
        let edit_cb = on_edited.clone();
        let sl = kit::slider_row(cur_pct, 20.0, 95.0, 1.0, move |val| {
            set_json_f64(
                &mut st.borrow_mut().draft,
                &["glass", "opacity"],
                (val / 100.0).clamp(0.20, 0.95),
            );
            edit_cb();
        });
        kit::card_row(
            &card,
            "Glass Opacity",
            Some("Percentage (20%–95%)"),
            true,
            &sl,
        );
    }
    // Glass Tint Alpha (0%..40%)
    {
        let cur_pct = (json_f64(&draft, &["glass", "tint_alpha"], 0.12) * 100.0).round();
        let st = state.clone();
        let edit_cb = on_edited.clone();
        let sl = kit::slider_row(cur_pct, 0.0, 40.0, 1.0, move |val| {
            set_json_f64(
                &mut st.borrow_mut().draft,
                &["glass", "tint_alpha"],
                (val / 100.0).clamp(0.0, 0.40),
            );
            edit_cb();
        });
        kit::card_row(
            &card,
            "Glass Tint Alpha",
            Some("Accent tint overlay (0%–40%)"),
            true,
            &sl,
        );
    }
    // Glass Blur Style
    {
        let cur = json_str(&draft, &["glass", "blur_style"]);
        let st = state.clone();
        let edit_cb = on_edited.clone();
        let seg = kit::segmented_control(
            &[("regular", "Regular"), ("clear", "Clear")],
            cur,
            move |val| {
                set_json_str(&mut st.borrow_mut().draft, &["glass", "blur_style"], &val);
                edit_cb();
            },
        );
        kit::card_row(
            &card,
            "Glass Blur Style",
            Some("Compositor glass material strength"),
            true,
            &seg,
        );
    }
    // Live Preview Across Windows
    {
        let live_on = state.borrow().live_preview;
        let ctx_l = ctx.clone();
        let st_l = state.clone();
        let rf_l = refresh_feedback.clone();
        let sw = kit::switch(live_on, move |on| {
            if let Err(e) = ctx_l.store.set_bool("theme_studio.live_preview", on) {
                st_l.borrow_mut().error = Some(e);
                rf_l();
                return;
            }
            let mut st = st_l.borrow_mut();
            st.live_preview = on;
            st.preview_active = on;
            DRAFT_CACHE.with(|c| {
                let d = st.draft.clone();
                *c.borrow_mut() = Some((d, on));
            });
            if on {
                st.evaluate_preview(&ctx_l, true);
            } else {
                theme::clear_studio_preview();
            }
            drop(st);
            rf_l();
        });
        kit::card_row(
            &card,
            "Live Preview Across Windows",
            Some("Apply draft edits live across open Flash windows while editing"),
            true,
            &sw,
        );
    }

    // Actions row
    {
        let slug = json_str(&draft, &["id"]).to_owned();
        let btns = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(css::ROW_SPACING as i32)
            .valign(Align::Center)
            .build();
        btns.append(reset_preview_holder);
        {
            let ctx_s = ctx.clone();
            let st_s = state.clone();
            let rf_s = refresh_feedback.clone();
            btns.append(&kit::button("Save", move || {
                save_draft(&ctx_s, &st_s, false, &rf_s);
            }));
        }
        {
            let ctx_s = ctx.clone();
            let st_s = state.clone();
            let rf_s = refresh_feedback.clone();
            btns.append(&kit::primary_button("Save & Activate", move || {
                save_draft(&ctx_s, &st_s, true, &rf_s);
            }));
        }
        kit::card_row(
            &card,
            "Actions",
            Some(&format!("Save to <data_dir>/themes/{slug}.flashtheme")),
            true,
            &btns,
        );
    }

    let foot = kit::note_muted(
        "Edit core swatches and glass sliders. Flash core derives all 31 semantic roles deterministically.",
    );
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    sec.append(&foot);
    sec
}

fn color_swatch_control(
    ctx: &Rc<SettingsContext>,
    state: &Rc<RefCell<StudioState>>,
    key: &'static str,
    initial_hex: &str,
    on_edited: &Rc<dyn Fn()>,
) -> GtkBox {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::ROW_SPACING as i32)
        .valign(Align::Center)
        .build();
    let hex_ref = Rc::new(RefCell::new(initial_hex.to_owned()));
    let area = DrawingArea::builder()
        .width_request(COLOR_DOT_SZ)
        .height_request(COLOR_DOT_SZ)
        .build();
    {
        let h = hex_ref.clone();
        area.set_draw_func(move |_, cr, w, hh| {
            let rgb = parse_hex_rgb(&h.borrow()).unwrap_or(0xFF6363);
            let p = theme::current_palette();
            crate::icons::rounded_path(cr, 0.5, 0.5, w as f64 - 1.0, hh as f64 - 1.0, 6.0);
            crate::icons::set_rgba(cr, rgb, 1.0);
            let _ = cr.fill_preserve();
            crate::icons::set_rgba(cr, p.stroke_control, 1.0);
            cr.set_line_width(tokens::launcher::DIVIDER_WIDTH);
            let _ = cr.stroke();
        });
    }
    let pick_btn = Button::builder()
        .tooltip_text("Pick color")
        .css_classes(["flash-settings-btn"])
        .build();
    pick_btn.set_child(Some(&area));
    pick_btn.set_size_request(COLOR_DOT_SZ + 8, COLOR_DOT_SZ + 6);

    let ed = kit::entry("#RRGGBB", initial_hex, HEX_FIELD_W);
    {
        let st = state.clone();
        let h = hex_ref.clone();
        let a = area.clone();
        let edit_cb = on_edited.clone();
        ed.connect_changed(move |e| {
            let txt = e.text().trim().to_ascii_uppercase();
            if parse_hex_rgb(&txt).is_some() {
                *h.borrow_mut() = txt.clone();
                a.queue_draw();
                set_json_str(&mut st.borrow_mut().draft, &["palette", key], &txt);
                edit_cb();
            }
        });
    }
    {
        let win = ctx.window.clone();
        let h = hex_ref;
        let ed_c = ed.clone();
        let a = area;
        pick_btn.connect_clicked(move |_| {
            let dialog = ColorDialog::builder()
                .title("Choose Color")
                .with_alpha(false)
                .modal(true)
                .build();
            let rgb = parse_hex_rgb(&h.borrow()).unwrap_or(0xFF6363);
            let initial = rgba_from_rgb(rgb);
            let ed_done = ed_c.clone();
            let h_done = h.clone();
            let a_done = a.clone();
            dialog.choose_rgba(
                Some(&win),
                Some(&initial),
                gio::Cancellable::NONE,
                move |res| {
                    let Ok(rgba) = res else { return };
                    let hex = format_hex_rgb(rgba_to_rgb(&rgba));
                    *h_done.borrow_mut() = hex.clone();
                    a_done.queue_draw();
                    ed_done.set_text(&hex);
                },
            );
        });
    }
    wrap.append(&pick_btn);
    wrap.append(&ed);
    wrap
}

pub(super) fn build_contrast_card(report: &ContrastReport) -> GtkBox {
    let (sec, card) = kit::section("WCAG 2.1 AA Contrast");
    let sub = if report.passes_aa {
        "All mandatory foreground/background text pairs meet WCAG 2.1 AA (4.5:1)"
    } else {
        "One or more text pairs are below WCAG 2.1 AA (4.5:1)"
    };
    kit::card_row(
        &card,
        "Overall Accessibility",
        Some(sub),
        true,
        &status_badge(
            if report.passes_aa {
                "WCAG AA"
            } else {
                "Low AA"
            },
            report.passes_aa,
            !report.passes_aa,
        ),
    );
    for check in &report.checks {
        let label = if check.pass {
            "Pass"
        } else if check.advisory {
            "Advisory"
        } else {
            "Low Contrast"
        };
        let pill = status_badge(label, check.pass, check.advisory);
        kit::card_row(
            &card,
            &check.pair,
            Some(&format!(
                "Ratio {:.2}:1 (min {:.1}:1)",
                check.ratio, check.min_ratio
            )),
            true,
            &pill,
        );
    }
    let foot = kit::note_muted(
        "Evaluated live in Flash core. Low-contrast themes can still be saved, with AA warnings.",
    );
    foot.set_margin_start(css::CARD_PAD_H as i32);
    foot.set_margin_end(css::CARD_PAD_H as i32);
    sec.append(&foot);
    sec
}

pub(super) fn json_str<'a>(val: &'a JsonValue, path: &[&str]) -> &'a str {
    let mut cur = val;
    for k in path {
        let Some(next) = cur.get(*k) else {
            return "";
        };
        cur = next;
    }
    cur.as_str().unwrap_or("")
}

pub(super) fn json_f64(val: &JsonValue, path: &[&str], fallback: f64) -> f64 {
    let mut cur = val;
    for k in path {
        let Some(next) = cur.get(*k) else {
            return fallback;
        };
        cur = next;
    }
    cur.as_f64().unwrap_or(fallback)
}

pub(super) fn set_json_str(val: &mut JsonValue, path: &[&str], next: &str) {
    let Some((&last, parents)) = path.split_last() else {
        return;
    };
    let mut cur = val;
    for k in parents {
        let Some(child) = cur.as_object_mut().and_then(|o| o.get_mut(*k)) else {
            return;
        };
        cur = child;
    }
    if let Some(o) = cur.as_object_mut() {
        o.insert(last.to_owned(), json!(next));
    }
}

pub(super) fn set_json_f64(val: &mut JsonValue, path: &[&str], next: f64) {
    let Some((&last, parents)) = path.split_last() else {
        return;
    };
    let mut cur = val;
    for k in parents {
        let Some(child) = cur.as_object_mut().and_then(|o| o.get_mut(*k)) else {
            return;
        };
        cur = child;
    }
    if let Some(o) = cur.as_object_mut() {
        o.insert(last.to_owned(), json!(next));
    }
}

/// Parses `#RRGGBB` or `RRGGBB` into `0xRRGGBB`.
pub(crate) fn parse_hex_rgb(raw: &str) -> Option<u32> {
    let s = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

pub(crate) fn format_hex_rgb(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

fn rgba_from_rgb(rgb: u32) -> gdk::RGBA {
    gdk::RGBA::new(
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
        1.0,
    )
}

fn rgba_to_rgb(rgba: &gdk::RGBA) -> u32 {
    let r = (rgba.red().clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (rgba.green().clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (rgba.blue().clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_rgb_round_trip_and_rejection() {
        assert_eq!(parse_hex_rgb("#ff6363"), Some(0xFF6363));
        assert_eq!(parse_hex_rgb("14161D"), Some(0x14161D));
        assert_eq!(parse_hex_rgb("#FFF"), None);
        assert_eq!(parse_hex_rgb("#GGGGGG"), None);
        assert_eq!(parse_hex_rgb(""), None);
        assert_eq!(format_hex_rgb(0x00A1B2), "#00A1B2");
    }
}
