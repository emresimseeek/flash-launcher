//! Composable native visual primitives for plugin protocol API 1.0.
//!
//! All numeric normalization, piecewise-linear speedometer ticks, WCAG 2.1 contrast ratios,
//! compass normalization, and SVG sanitization happen in the core so Mac and Windows renderers
//! stay pure display layers.

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::limits::{
    DASHBOARD_MAX_COLUMNS, ICON_NAME_BYTES, PATH_BYTES, STRIP_ITEMS, TEXT_BYTES, VISUAL_LABEL_BYTES,
};
use crate::rich_ui::{BadgeTone, clean_hex_color, clean_icon_name};
use crate::row::{cut, image_ref_ok};

/// Piecewise-linear tick stops for the Ookla-style Mbps speedometer gauge.
pub const SPEED_MBPS_TICKS: [f64; 9] = [0.0, 5.0, 10.0, 50.0, 100.0, 250.0, 500.0, 750.0, 1000.0];

/// Full sweep angle of the speedometer gauge in decidegrees (240.0 degrees).
pub const GAUGE_SWEEP_DECIDEGREES: u16 = 2400;

/// WCAG 2.1 contrast pass bit: normal text AA (>= 4.5:1).
pub const CONTRAST_PASS_AA_NORMAL: u32 = 1;
/// WCAG 2.1 contrast pass bit: large text AA (>= 3.0:1).
pub const CONTRAST_PASS_AA_LARGE: u32 = 2;
/// WCAG 2.1 contrast pass bit: normal text AAA (>= 7.0:1).
pub const CONTRAST_PASS_AAA_NORMAL: u32 = 4;
/// WCAG 2.1 contrast pass bit: large text AAA (>= 4.5:1).
pub const CONTRAST_PASS_AAA_LARGE: u32 = 8;

/// Maximum UTF-8 bytes of sanitized inline SVG payload in `RowVisual::Image`.
pub const INLINE_SVG_MAX_BYTES: usize = 64 * 1024;

/// Scale curve for a [`RowVisual::Gauge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum GaugeScale {
    /// Linear `0..=max` mapping.
    #[default]
    Linear,
    /// Piecewise-linear Mbps speedometer ticks (`0, 5, 10, 50, 100, 250, 500, 750, 1000`).
    SpeedMbps,
}

impl GaugeScale {
    /// Numeric tag shared with the C ABI (`0 = linear`, `1 = speedMbps`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            GaugeScale::Linear => 0,
            GaugeScale::SpeedMbps => 1,
        }
    }
}

/// Visual presentation style for a list header filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum FilterStyle {
    /// Standard popup/dropdown selector (default).
    #[default]
    Dropdown,
    /// Segmented tab strip (`LAYOUT_FLAG_FILTER_TABS`).
    Tabs,
}

/// Tree disclosure state for hierarchical inspector rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RowDisclosure {
    /// Leaf node (no chevron).
    #[default]
    None,
    /// Expandable parent currently collapsed.
    Collapsed,
    /// Expandable parent currently expanded.
    Expanded,
}

impl RowDisclosure {
    /// Numeric ABI tag (`0 = none`, `1 = collapsed`, `2 = expanded`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            RowDisclosure::None => 0,
            RowDisclosure::Collapsed => 1,
            RowDisclosure::Expanded => 2,
        }
    }
}

/// Semantic backdrop token for a plugin block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum BackdropToken {
    /// Standard launcher surface (default).
    #[default]
    Default,
    /// Clear daytime sky gradient tint.
    ClearDay,
    /// Clear nighttime deep indigo tint.
    ClearNight,
    /// Overcast slate tint.
    Cloudy,
    /// Rainy blue-slate tint.
    Rain,
    /// Cold icy snow tint.
    Snow,
    /// Storm dark violet-slate tint.
    Storm,
    /// Neutral high-contrast studio canvas tint.
    Studio,
    /// Subtle brand accent tint.
    Accent,
}

impl BackdropToken {
    /// Numeric ABI tag (`0..=8`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            BackdropToken::Default => 0,
            BackdropToken::ClearDay => 1,
            BackdropToken::ClearNight => 2,
            BackdropToken::Cloudy => 3,
            BackdropToken::Rain => 4,
            BackdropToken::Snow => 5,
            BackdropToken::Storm => 6,
            BackdropToken::Studio => 7,
            BackdropToken::Accent => 8,
        }
    }

    /// Canonical kebab-case token name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            BackdropToken::Default => "default",
            BackdropToken::ClearDay => "clear-day",
            BackdropToken::ClearNight => "clear-night",
            BackdropToken::Cloudy => "cloudy",
            BackdropToken::Rain => "rain",
            BackdropToken::Snow => "snow",
            BackdropToken::Storm => "storm",
            BackdropToken::Studio => "studio",
            BackdropToken::Accent => "accent",
        }
    }
}

/// Block-level live progress bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlockProgress {
    /// Completion in permille (`0..=1000`).
    pub permille: u16,
    /// Optional short status label (at most 64 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Semantic colour tone.
    #[serde(default)]
    pub tone: BadgeTone,
}

/// Explicit Bento dashboard grid cell placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RowCell {
    /// Zero-based column offset (`0..columns`).
    pub x: u8,
    /// Zero-based row unit offset (`0..32`).
    pub y: u8,
    /// Column span (`1..=columns`).
    pub w: u8,
    /// Row unit span (`1..=8`).
    pub h: u8,
}

/// One item in a horizontal strip primitive (e.g. hourly weather forecast).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StripItem {
    /// Short top label (e.g. `"Now"`, `"14:00"`).
    pub label: String,
    /// Short bottom value (e.g. `"18°"`).
    pub value: String,
    /// Optional semantic icon token name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional semantic tone.
    #[serde(default)]
    pub tone: BadgeTone,
}

/// Composable native visual primitive attached to a plugin row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RowVisual {
    /// Radial speedometer / numeric gauge (`speed-test`, resource meters).
    #[serde(rename_all = "camelCase")]
    Gauge {
        /// Current numeric reading.
        value: f64,
        /// Upper bound for `linear` scale (default `100.0`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        /// Optional unit text (e.g. `"Mbps"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        /// Scale curve (`"linear"` or `"speedMbps"`).
        #[serde(default)]
        scale: GaugeScale,
        /// Semantic colour tone.
        #[serde(default)]
        tone: BadgeTone,
        /// Optional secondary label under the reading.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Positioned min..max capsule range bar (e.g. daily temperature range).
    #[serde(rename_all = "camelCase")]
    Range {
        /// Lower value inside `[domainMin, domainMax]`.
        low: f64,
        /// Upper value inside `[domainMin, domainMax]`.
        high: f64,
        /// Domain minimum.
        domain_min: f64,
        /// Domain maximum.
        domain_max: f64,
        /// Optional left label (e.g. `"12°"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        low_label: Option<String>,
        /// Optional right label (e.g. `"21°"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        high_label: Option<String>,
        /// Semantic colour tone.
        #[serde(default)]
        tone: BadgeTone,
    },
    /// 360-degree directional compass (e.g. wind direction).
    #[serde(rename_all = "camelCase")]
    Compass {
        /// Bearing in degrees (`0` = North, clockwise).
        degrees: f64,
        /// Optional primary label (defaults to 16-point cardinal direction).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Optional secondary reading (e.g. `"18 km/h"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sublabel: Option<String>,
        /// Semantic colour tone.
        #[serde(default)]
        tone: BadgeTone,
    },
    /// Semicircular progress arc (e.g. sunrise/sunset, UV index, humidity).
    #[serde(rename_all = "camelCase")]
    Arc {
        /// Current value.
        value: f64,
        /// Minimum domain value.
        min: f64,
        /// Maximum domain value.
        max: f64,
        /// Optional center/caption label.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Semantic colour tone.
        #[serde(default)]
        tone: BadgeTone,
    },
    /// Horizontal scrollable strip of compact label/icon/value tiles (at most 24).
    #[serde(rename_all = "camelCase")]
    Strip {
        /// Strip items in display order.
        items: Vec<StripItem>,
    },
    /// Live WCAG 2.1 contrast preview card (ratio and AA/AAA badges computed in core).
    #[serde(rename_all = "camelCase")]
    Contrast {
        /// Foreground `#RGB` or `#RRGGBB` hex colour.
        foreground: String,
        /// Background `#RGB` or `#RRGGBB` hex colour.
        background: String,
        /// Optional short preview sample string (default `"Aa"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample: Option<String>,
    },
    /// Image or sanitized inline SVG preview canvas with optional transparency checkerboard.
    #[serde(rename_all = "camelCase")]
    Image {
        /// Verified image reference (`plugin_image_open`) or inline `<svg ...>` markup.
        src: String,
        /// Draw a transparency checkerboard behind the image.
        #[serde(default)]
        checkerboard: bool,
        /// Optional caption below the canvas.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
    /// Horizontal progress timeline with start and end labels.
    #[serde(rename_all = "camelCase")]
    Timeline {
        /// Start endpoint label.
        start_label: String,
        /// End endpoint label.
        end_label: String,
        /// Normalized progress (`0.0..=1.0`).
        progress: f64,
        /// Semantic colour tone.
        #[serde(default)]
        tone: BadgeTone,
    },
    /// Host-ticked live countdown (zero plugin update budget spent on ticks).
    #[serde(rename_all = "camelCase")]
    Countdown {
        /// Target Unix epoch timestamp in milliseconds.
        target_epoch_ms: i64,
        /// Optional total duration in milliseconds for progress bar fill.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_ms: Option<u64>,
        /// Optional short label.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Semantic colour tone.
        #[serde(default)]
        tone: BadgeTone,
    },
    /// Host-native document / PDF page preview (`PDFKit` / `Windows.Data.Pdf`).
    #[serde(rename_all = "camelCase")]
    DocumentPage {
        /// Absolute file path (or relative files path for box plugins).
        path: String,
        /// 1-based page number to preview.
        page: u32,
        /// Total page count in the document.
        total_pages: u32,
        /// Optional caption.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
}

/// Core-validated and pre-computed visual primitive ready for ABI layout record encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckedRowVisual {
    /// Gauge with core-computed permille (`0..=1000`) and angle (`0..=2400` decidegrees).
    Gauge {
        /// Formatted reading (`value` + optional `unit`).
        display: String,
        /// Optional caption label.
        label: String,
        /// Normalized `0..=1000` permille.
        permille: u16,
        /// Needle sweep angle in decidegrees (`0..=2400`).
        angle_decideg: u16,
        /// Scale kind.
        scale: GaugeScale,
        /// Semantic tone.
        tone: BadgeTone,
    },
    /// Range bar with core-computed `start_permille` and `end_permille`.
    Range {
        /// Start position (`0..=1000`).
        start_permille: u16,
        /// End position (`start_permille..=1000`).
        end_permille: u16,
        /// Left label.
        low_label: String,
        /// Right label.
        high_label: String,
        /// Semantic tone.
        tone: BadgeTone,
    },
    /// Compass with normalized bearing (`0..360`).
    Compass {
        /// Normalized degrees `0..360`.
        degrees: u16,
        /// Primary label (cardinal or custom).
        label: String,
        /// Secondary reading.
        sublabel: String,
        /// Semantic tone.
        tone: BadgeTone,
    },
    /// Arc gauge with normalized `0..=1000` permille.
    Arc {
        /// Normalized `0..=1000` permille.
        permille: u16,
        /// Label.
        label: String,
        /// Semantic tone.
        tone: BadgeTone,
    },
    /// Checked horizontal strip items.
    Strip {
        /// Sanitized strip items.
        items: Vec<StripItem>,
    },
    /// Contrast card with core-computed WCAG 2.1 ratio (`x100`) and pass bitmask.
    Contrast {
        /// Canonical `#RRGGBB` foreground.
        foreground: String,
        /// Canonical `#RRGGBB` background.
        background: String,
        /// Sample text.
        sample: String,
        /// Contrast ratio multiplied by 100 (e.g. `450` = `4.50:1`).
        ratio_x100: u32,
        /// `CONTRAST_PASS_*` bitmask.
        pass_flags: u32,
    },
    /// Verified image reference or sanitized inline SVG preview.
    Image {
        /// Verified image reference or sanitized SVG markup.
        src: String,
        /// Whether to draw checkerboard behind the preview.
        checkerboard: bool,
        /// Caption.
        caption: String,
    },
    /// Timeline progress bar.
    Timeline {
        /// Start label.
        start_label: String,
        /// End label.
        end_label: String,
        /// Normalized `0..=1000` permille.
        permille: u16,
        /// Semantic tone.
        tone: BadgeTone,
    },
    /// Live host-ticked countdown.
    Countdown {
        /// Target Unix epoch milliseconds.
        target_epoch_ms: i64,
        /// Total duration in seconds (`0` if unspecified).
        total_secs: u32,
        /// Label.
        label: String,
        /// Semantic tone.
        tone: BadgeTone,
    },
    /// Document page preview reference.
    DocumentPage {
        /// Checked document path.
        path: String,
        /// 1-based page number.
        page: u32,
        /// Total pages.
        total_pages: u32,
        /// Caption.
        caption: String,
    },
}

/// Computes normalized `0..=1000` permille for a Mbps value along [`SPEED_MBPS_TICKS`].
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0.0..=1000.0 before integer cast"
)]
pub fn speed_mbps_permille(mbps: f64) -> u16 {
    if !mbps.is_finite() || mbps <= 0.0 {
        return 0;
    }
    let last_idx = SPEED_MBPS_TICKS.len() - 1;
    if mbps >= SPEED_MBPS_TICKS[last_idx] {
        return 1000;
    }
    for i in 0..last_idx {
        let lo = SPEED_MBPS_TICKS[i];
        let hi = SPEED_MBPS_TICKS[i + 1];
        if mbps <= hi {
            let frac = (mbps - lo) / (hi - lo);
            let idx_f = f64::from(u32::try_from(i).unwrap_or(0));
            let last_f = f64::from(u32::try_from(last_idx).unwrap_or(1));
            let seg = (idx_f + frac) / last_f;
            return (seg * 1000.0).round().clamp(0.0, 1000.0) as u16;
        }
    }
    1000
}

/// Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) between two canonical `#RRGGBB` hex strings.
#[must_use]
pub fn wcag_contrast_ratio(fg_hex: &str, bg_hex: &str) -> Option<f64> {
    let l1 = relative_luminance(fg_hex)?;
    let l2 = relative_luminance(bg_hex)?;
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    Some((hi + 0.05) / (lo + 0.05))
}

fn relative_luminance(hex: &str) -> Option<f64> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
    let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
    let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
    let lin = |c: u8| {
        let s = f64::from(c) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}

/// 16-point compass cardinal label for a normalized bearing (`0..360`).
#[must_use]
pub fn cardinal_16(degrees: u16) -> &'static str {
    const DIRS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let idx = ((u32::from(degrees % 360) * 16 + 180) / 360) as usize % 16;
    DIRS[idx]
}

/// Validates and sanitizes inline `<svg ...>` markup by refusing dangerous active elements/handlers.
#[must_use]
pub fn sanitize_inline_svg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > INLINE_SVG_MAX_BYTES
        || !trimmed.starts_with("<svg")
        || !trimmed.ends_with("</svg>")
        || trimmed.contains('\0')
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    for forbidden in [
        "<script",
        "<foreignobject",
        "<iframe",
        "<object",
        "<embed",
        "javascript:",
        "vbscript:",
        "onload=",
        "onerror=",
        "onclick=",
        "onmouseover=",
        "href=\"http",
        "href='http",
    ] {
        if lower.contains(forbidden) {
            return None;
        }
    }
    Some(trimmed.to_owned())
}

/// Validates a [`RowCell`] against the maximum dashboard column budget (`1..=6`).
#[must_use]
pub fn check_row_cell(cell: Option<RowCell>) -> Option<RowCell> {
    let c = cell?;
    let max_cols = u8::try_from(DASHBOARD_MAX_COLUMNS).unwrap_or(6);
    if c.w == 0 || c.h == 0 || c.h > 8 || c.y >= 32 || c.x >= max_cols {
        return None;
    }
    if u16::from(c.x) + u16::from(c.w) > u16::from(max_cols) {
        return None;
    }
    Some(c)
}

/// Validates and cuts [`BlockProgress`].
#[must_use]
pub fn check_block_progress(progress: Option<BlockProgress>) -> Option<BlockProgress> {
    let p = progress?;
    let mut label = p
        .label
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(l) = label.as_mut() {
        cut(l, VISUAL_LABEL_BYTES);
    }
    Some(BlockProgress {
        permille: p.permille.min(1000),
        label,
        tone: p.tone,
    })
}

/// Validates and normalizes a [`RowVisual`] in core.
#[must_use]
pub fn check_row_visual(visual: Option<RowVisual>, is_box: bool) -> Option<CheckedRowVisual> {
    match visual? {
        RowVisual::Gauge {
            value,
            max,
            unit,
            scale,
            tone,
            label,
        } => check_gauge(value, max, unit.as_deref(), scale, tone, label),
        RowVisual::Range {
            low,
            high,
            domain_min,
            domain_max,
            low_label,
            high_label,
            tone,
        } => check_range(
            low, high, domain_min, domain_max, low_label, high_label, tone,
        ),
        RowVisual::Compass {
            degrees,
            label,
            sublabel,
            tone,
        } => check_compass(degrees, label.as_deref(), sublabel, tone),
        RowVisual::Arc {
            value,
            min,
            max,
            label,
            tone,
        } => check_arc(value, min, max, label, tone),
        RowVisual::Strip { items } => check_strip(items),
        RowVisual::Contrast {
            foreground,
            background,
            sample,
        } => check_contrast(foreground, background, sample.as_deref()),
        RowVisual::Image {
            src,
            checkerboard,
            caption,
        } => check_image(src, checkerboard, caption, is_box),
        RowVisual::Timeline {
            start_label,
            end_label,
            progress,
            tone,
        } => check_timeline(&start_label, &end_label, progress, tone),
        RowVisual::Countdown {
            target_epoch_ms,
            total_ms,
            label,
            tone,
        } => Some(check_countdown(target_epoch_ms, total_ms, label, tone)),
        RowVisual::DocumentPage {
            path,
            page,
            total_pages,
            caption,
        } => check_document_page(path, page, total_pages, caption),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0.0..=1000.0 before cast"
)]
fn check_gauge(
    value: f64,
    max: Option<f64>,
    unit: Option<&str>,
    scale: GaugeScale,
    tone: BadgeTone,
    label: Option<String>,
) -> Option<CheckedRowVisual> {
    if !value.is_finite() {
        return None;
    }
    let permille = match scale {
        GaugeScale::SpeedMbps => speed_mbps_permille(value),
        GaugeScale::Linear => {
            let upper = max.filter(|m| m.is_finite() && *m > 0.0).unwrap_or(100.0);
            ((value / upper).clamp(0.0, 1.0) * 1000.0).round() as u16
        }
    };
    let angle_decideg =
        ((u32::from(permille) * u32::from(GAUGE_SWEEP_DECIDEGREES) + 500) / 1000) as u16;
    let num = format_compact_number(value);
    let mut display = match unit.map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => format!("{num} {u}"),
        None => num,
    };
    cut(&mut display, VISUAL_LABEL_BYTES);
    let mut lbl = label.unwrap_or_default().trim().to_owned();
    cut(&mut lbl, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::Gauge {
        display,
        label: lbl,
        permille,
        angle_decideg,
        scale,
        tone,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0.0..=1000.0 before cast"
)]
fn check_range(
    low: f64,
    high: f64,
    domain_min: f64,
    domain_max: f64,
    low_label: Option<String>,
    high_label: Option<String>,
    tone: BadgeTone,
) -> Option<CheckedRowVisual> {
    if !low.is_finite()
        || !high.is_finite()
        || !domain_min.is_finite()
        || !domain_max.is_finite()
        || domain_max <= domain_min
    {
        return None;
    }
    let span = domain_max - domain_min;
    let lo = low.min(high);
    let hi = low.max(high);
    let start_permille = (((lo - domain_min) / span).clamp(0.0, 1.0) * 1000.0).round() as u16;
    let end_permille = (((hi - domain_min) / span).clamp(0.0, 1.0) * 1000.0).round() as u16;
    let mut ll = low_label.unwrap_or_else(|| format_compact_number(lo));
    let mut hl = high_label.unwrap_or_else(|| format_compact_number(hi));
    cut(&mut ll, VISUAL_LABEL_BYTES);
    cut(&mut hl, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::Range {
        start_permille,
        end_permille: end_permille.max(start_permille),
        low_label: ll,
        high_label: hl,
        tone,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rem_euclid(360.0) stays in 0.0..=360.0 before cast"
)]
fn check_compass(
    degrees: f64,
    label: Option<&str>,
    sublabel: Option<String>,
    tone: BadgeTone,
) -> Option<CheckedRowVisual> {
    if !degrees.is_finite() {
        return None;
    }
    let norm = (degrees.rem_euclid(360.0).round() as u16) % 360;
    let mut lbl = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| cardinal_16(norm).to_owned(), str::to_owned);
    cut(&mut lbl, VISUAL_LABEL_BYTES);
    let mut sub = sublabel.unwrap_or_default().trim().to_owned();
    cut(&mut sub, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::Compass {
        degrees: norm,
        label: lbl,
        sublabel: sub,
        tone,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0.0..=1000.0 before cast"
)]
fn check_arc(
    value: f64,
    min: f64,
    max: f64,
    label: Option<String>,
    tone: BadgeTone,
) -> Option<CheckedRowVisual> {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return None;
    }
    let permille = (((value - min) / (max - min)).clamp(0.0, 1.0) * 1000.0).round() as u16;
    let mut lbl = label.unwrap_or_default().trim().to_owned();
    cut(&mut lbl, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::Arc {
        permille,
        label: lbl,
        tone,
    })
}

fn check_strip(items: Vec<StripItem>) -> Option<CheckedRowVisual> {
    let mut out = Vec::with_capacity(items.len().min(STRIP_ITEMS));
    for item in items.into_iter().take(STRIP_ITEMS) {
        let mut label = item.label.trim().to_owned();
        let mut value = item.value.trim().to_owned();
        cut(&mut label, VISUAL_LABEL_BYTES);
        cut(&mut value, VISUAL_LABEL_BYTES);
        if label.is_empty() && value.is_empty() {
            continue;
        }
        let icon = clean_icon_name(item.icon).map(|mut s| {
            cut(&mut s, ICON_NAME_BYTES);
            s
        });
        out.push(StripItem {
            label,
            value,
            icon,
            tone: item.tone,
        });
    }
    (!out.is_empty()).then_some(CheckedRowVisual::Strip { items: out })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ratio_x100 clamped into 100.0..=2100.0 before cast"
)]
fn check_contrast(
    foreground: String,
    background: String,
    sample: Option<&str>,
) -> Option<CheckedRowVisual> {
    let fg = clean_hex_color(Some(foreground))?;
    let bg = clean_hex_color(Some(background))?;
    let ratio = wcag_contrast_ratio(&fg, &bg)?;
    let ratio_x100 = (ratio * 100.0).round().clamp(100.0, 2100.0) as u32;
    let mut pass_flags = 0u32;
    if ratio >= 4.5 {
        pass_flags |= CONTRAST_PASS_AA_NORMAL | CONTRAST_PASS_AAA_LARGE;
    }
    if ratio >= 3.0 {
        pass_flags |= CONTRAST_PASS_AA_LARGE;
    }
    if ratio >= 7.0 {
        pass_flags |= CONTRAST_PASS_AAA_NORMAL;
    }
    let mut text = sample
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Aa")
        .to_owned();
    cut(&mut text, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::Contrast {
        foreground: fg,
        background: bg,
        sample: text,
        ratio_x100,
        pass_flags,
    })
}

fn check_image(
    src: String,
    checkerboard: bool,
    caption: Option<String>,
    is_box: bool,
) -> Option<CheckedRowVisual> {
    let checked_src = if src.trim_start().starts_with("<svg") {
        sanitize_inline_svg(&src)?
    } else if image_ref_ok(&src, is_box) {
        src
    } else {
        return None;
    };
    let mut cap = caption.unwrap_or_default().trim().to_owned();
    cut(&mut cap, TEXT_BYTES.min(256));
    Some(CheckedRowVisual::Image {
        src: checked_src,
        checkerboard,
        caption: cap,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0.0..=1000.0 before cast"
)]
fn check_timeline(
    start_label: &str,
    end_label: &str,
    progress: f64,
    tone: BadgeTone,
) -> Option<CheckedRowVisual> {
    if !progress.is_finite() {
        return None;
    }
    let permille = (progress.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let mut s = start_label.trim().to_owned();
    let mut e = end_label.trim().to_owned();
    cut(&mut s, VISUAL_LABEL_BYTES);
    cut(&mut e, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::Timeline {
        start_label: s,
        end_label: e,
        permille,
        tone,
    })
}

fn check_countdown(
    target_epoch_ms: i64,
    total_ms: Option<u64>,
    label: Option<String>,
    tone: BadgeTone,
) -> CheckedRowVisual {
    let total_secs = total_ms.map_or(0, |ms| u32::try_from(ms / 1000).unwrap_or(u32::MAX));
    let mut lbl = label.unwrap_or_default().trim().to_owned();
    cut(&mut lbl, VISUAL_LABEL_BYTES);
    CheckedRowVisual::Countdown {
        target_epoch_ms,
        total_secs,
        label: lbl,
        tone,
    }
}

fn check_document_page(
    path: String,
    page: u32,
    total_pages: u32,
    caption: Option<String>,
) -> Option<CheckedRowVisual> {
    if path.is_empty() || path.len() > PATH_BYTES || path.contains('\0') || page == 0 {
        return None;
    }
    let mut cap = caption.unwrap_or_default().trim().to_owned();
    cut(&mut cap, VISUAL_LABEL_BYTES);
    Some(CheckedRowVisual::DocumentPage {
        path,
        page,
        total_pages: total_pages.max(page),
        caption: cap,
    })
}

fn format_compact_number(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}
