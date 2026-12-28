//! Split Calculator & Currency Converter hero card (`Input → Result`), ported from
//! `apps/mac/Flash/Sources/FlashKit/Launcher/CalcHeroView.swift`.

use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation};

use crate::tokens;

/// `StitchLookupCalcMetrics.swift`: `calcHeroHeight` (122 pt).
pub const CALC_HERO_HEIGHT: i32 = 122;
/// `StitchLookupCalcMetrics.swift`: `calcCompactThreshold` (15 chars).
const CALC_COMPACT_THRESHOLD: usize = 15;
/// `StitchLookupCalcMetrics.swift`: `calcExprCompactThreshold` (22 chars).
const CALC_EXPR_COMPACT_THRESHOLD: usize = 22;

/// Widgets for the calculator split hero card shown above the result list.
pub struct CalcHero {
    pub root: GtkBox,
    left_cat: Label,
    left_value: Label,
    left_note: Label,
    right_dot: GtkBox,
    right_cat: Label,
    right_value: Label,
}

impl CalcHero {
    pub fn new() -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .height_request(CALC_HERO_HEIGHT)
            .visible(false)
            .css_classes(["flash-calc-hero-wrap"])
            .build();

        let card = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .valign(Align::Fill)
            .vexpand(true)
            .hexpand(true)
            .css_classes(["flash-calc-hero-card"])
            .build();

        // Left column: EXPRESSION / CONVERSION
        let left_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .valign(Align::Center)
            .halign(Align::Fill)
            .css_classes(["flash-calc-col"])
            .build();
        let left_cat = Label::builder()
            .label("EXPRESSION")
            .halign(Align::Center)
            .css_classes(["flash-calc-micro"])
            .build();
        let left_value = Label::builder()
            .label("")
            .halign(Align::Center)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-calc-expr"])
            .build();
        let left_note = Label::builder()
            .label("")
            .halign(Align::Center)
            .ellipsize(pango::EllipsizeMode::End)
            .visible(false)
            .css_classes(["flash-calc-note"])
            .build();
        left_col.append(&left_cat);
        left_col.append(&left_value);
        left_col.append(&left_note);

        // Center arrow badge
        let arrow_size = tokens::calc::ARROW_SIZE as i32;
        let arrow_circle = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(false)
            .vexpand(false)
            .width_request(arrow_size)
            .height_request(arrow_size)
            .css_classes(["flash-calc-arrow"])
            .build();
        let arrow_lbl = Label::builder()
            .label("\u{2192}")
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(true)
            .css_classes(["flash-calc-arrow-glyph"])
            .build();
        arrow_circle.append(&arrow_lbl);

        // Right column: RESULT / currency tag
        let right_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .valign(Align::Center)
            .halign(Align::Fill)
            .css_classes(["flash-calc-col"])
            .build();
        let right_cat_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-calc-cat-row"])
            .build();
        let dot_size = tokens::calc::DOT_SIZE as i32;
        let right_dot = GtkBox::builder()
            .width_request(dot_size)
            .height_request(dot_size)
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-calc-dot"])
            .build();
        let right_cat = Label::builder()
            .label("RESULT")
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-calc-micro"])
            .build();
        right_cat_row.append(&right_dot);
        right_cat_row.append(&right_cat);

        let right_value = Label::builder()
            .label("")
            .halign(Align::Center)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-calc-answer"])
            .build();
        let right_hint = Label::builder()
            .label("\u{21B5} Copy  \u{00B7}  \u{2318}\u{21B5} Paste")
            .halign(Align::Center)
            .css_classes(["flash-calc-note"])
            .build();
        right_col.append(&right_cat_row);
        right_col.append(&right_value);
        right_col.append(&right_hint);

        card.append(&left_col);
        card.append(&arrow_circle);
        card.append(&right_col);
        root.append(&card);

        Self {
            root,
            left_cat,
            left_value,
            left_note,
            right_dot,
            right_cat,
            right_value,
        }
    }

    pub fn update(&self, expression: &str, answer: &str, tag: &str) {
        let (expr, note) = split_expression_and_note(expression);
        let display_expr = if expr.is_empty() { answer } else { expr };
        let lower = display_expr.to_ascii_lowercase();
        let is_conversion = !note.is_empty()
            || lower.contains(" to ")
            || lower.contains(" in ")
            || lower.contains(" as ");

        self.left_cat.set_label(if is_conversion {
            "CONVERSION"
        } else {
            "EXPRESSION"
        });
        self.left_value.set_label(display_expr);
        if display_expr.chars().count() > CALC_EXPR_COMPACT_THRESHOLD {
            self.left_value.add_css_class("compact");
        } else {
            self.left_value.remove_css_class("compact");
        }
        self.left_note.set_label(note);
        self.left_note.set_visible(!note.is_empty());

        self.right_value.set_label(answer);
        if answer.chars().count() > CALC_COMPACT_THRESHOLD {
            self.right_value.add_css_class("compact");
        } else {
            self.right_value.remove_css_class("compact");
        }

        let trimmed_tag = tag.trim();
        let specific_tag =
            !trimmed_tag.is_empty() && !trimmed_tag.eq_ignore_ascii_case("calculator");
        let show_dot = specific_tag && is_conversion;
        self.right_dot.set_visible(show_dot);
        let right_label = if specific_tag {
            trimmed_tag.to_ascii_uppercase()
        } else {
            "RESULT".to_owned()
        };
        self.right_cat.set_label(&right_label);
        if show_dot {
            self.right_cat.add_css_class("live");
        } else {
            self.right_cat.remove_css_class("live");
        }
        self.root.set_visible(true);
    }

    pub fn hide(&self) {
        self.root.set_visible(false);
    }
}

/// Splits `"100 usd to try · ECB reference rate"` into `("100 usd to try", "ECB reference rate")`.
pub fn split_expression_and_note(raw: &str) -> (&str, &str) {
    let trimmed = raw.trim();
    for sep in [" \u{00B7} ", " \u{2022} "] {
        if let Some((expr, note)) = trimmed.split_once(sep) {
            let e = expr.trim();
            let n = note.trim();
            if !e.is_empty() {
                return (e, n);
            }
        }
    }
    (trimmed, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_expression_and_rate_note() {
        assert_eq!(
            split_expression_and_note("100 usd to eur \u{00B7} ECB reference rate"),
            ("100 usd to eur", "ECB reference rate")
        );
        assert_eq!(split_expression_and_note("2 + 2"), ("2 + 2", ""));
    }
}
