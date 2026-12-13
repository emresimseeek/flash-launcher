//! Pure-Rust WCAG 2.1 AA contrast ratio calculator for Theme Studio.

use serde::{Deserialize, Serialize};

use super::schema::ResolvedPalette;

/// One evaluated foreground/background contrast pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastCheck {
    /// Pair identifier (`"text_primary/surface"`, etc.).
    pub pair: String,
    /// Foreground role name.
    pub foreground_role: String,
    /// Background role name.
    pub background_role: String,
    /// Computed WCAG 2.1 contrast ratio (rounded to 2 decimals, `1.0..=21.0`).
    pub ratio: f64,
    /// Minimum threshold (`4.5` for normal AA text, `1.5` advisory for borders).
    pub min_ratio: f64,
    /// True when `ratio >= min_ratio`.
    pub pass: bool,
    /// Advisory checks inform the author without failing overall AA status.
    pub advisory: bool,
}

/// Complete WCAG 2.1 AA contrast report for a resolved theme palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastReport {
    /// True iff all non-advisory AA checks pass (`ratio >= min_ratio`).
    pub passes_aa: bool,
    /// Individual pair measurements.
    pub checks: Vec<ContrastCheck>,
}

/// Computes the WCAG 2.1 relative luminance (`0.0..=1.0`) of an `0xRRGGBB` sRGB color.
#[must_use]
pub fn relative_luminance(rgb: u32) -> f64 {
    let r = linearize_channel(f64::from((rgb >> 16) & 0xFF) / 255.0);
    let g = linearize_channel(f64::from((rgb >> 8) & 0xFF) / 255.0);
    let b = linearize_channel(f64::from(rgb & 0xFF) / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Computes the WCAG 2.1 contrast ratio (`1.0..=21.0`) between two `0xRRGGBB` sRGB colors.
#[must_use]
pub fn contrast_ratio(fg_rgb: u32, bg_rgb: u32) -> f64 {
    let l1 = relative_luminance(fg_rgb);
    let l2 = relative_luminance(bg_rgb);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Evaluates all standard WCAG 2.1 AA contrast pairs for `resolved`.
#[must_use]
pub fn evaluate_contrast(resolved: &ResolvedPalette) -> ContrastReport {
    let pairs: [(&str, &str, &str, f64, bool); 6] = [
        (
            "text_primary/surface",
            "text_primary",
            "bg_window",
            4.5,
            false,
        ),
        (
            "text_secondary/surface",
            "text_secondary",
            "bg_window",
            4.5,
            false,
        ),
        (
            "text_primary/elevated",
            "text_primary",
            "bg_elevated",
            4.5,
            false,
        ),
        (
            "accent_on_fill/accent",
            "accent_on_fill",
            "accent_fill",
            4.5,
            false,
        ),
        (
            "accent_text/surface",
            "accent_text",
            "bg_window",
            4.5,
            false,
        ),
        ("border/surface", "stroke_control", "bg_window", 1.5, true),
    ];
    let mut checks = Vec::with_capacity(pairs.len());
    let mut passes_aa = true;
    for (pair, fg_role, bg_role, min_ratio, advisory) in pairs {
        let fg = resolved.roles_rgb.get(fg_role).copied().unwrap_or(0);
        let bg = resolved.roles_rgb.get(bg_role).copied().unwrap_or(0);
        let raw = contrast_ratio(fg, bg);
        let pass = raw >= min_ratio;
        if !advisory && !pass {
            passes_aa = false;
        }
        let rounded = (raw * 100.0).round() / 100.0;
        checks.push(ContrastCheck {
            pair: pair.to_owned(),
            foreground_role: fg_role.to_owned(),
            background_role: bg_role.to_owned(),
            ratio: rounded,
            min_ratio,
            pass,
            advisory,
        });
    }
    ContrastReport { passes_aa, checks }
}

fn linearize_channel(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
