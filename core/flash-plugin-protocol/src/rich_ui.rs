//! Rich UI protocol v1 and v1.13 types: semantic row badges, token icons, split-view row
//! details, filter dropdowns, empty views, cursor pagination, action metadata/confirmations,
//! live toast / floating HUD notifications, dashboard metrics/sparklines, and grid swatch/glyphs.

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::limits::{
    BADGE_TEXT_BYTES, BADGES_PER_ROW, CONFIRM_TEXT_BYTES, CURSOR_BYTES, FILTER_GROUPS,
    FILTER_OPTIONS, GLYPH_BYTES, HUD_TITLE_BYTES, ICON_NAME_BYTES, METADATA_ENTRIES,
    METRIC_VALUE_BYTES, SECTION_NAME_BYTES, SPARKLINE_POINTS, TEXT_BYTES, TOAST_ID_BYTES,
    TOAST_MESSAGE_BYTES, TOAST_TITLE_BYTES,
};
use crate::pages::MetadataEntry;
use crate::row::{cut, url_ok};
use crate::visuals::FilterStyle;

/// Semantic colour tone for a row badge pill (mapped to design tokens).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum BadgeTone {
    /// Neutral muted pill (default).
    #[default]
    Neutral,
    /// Primary brand accent pill.
    Accent,
    /// Positive / active / passing pill.
    Success,
    /// Caution / pending pill.
    Warning,
    /// Destructive / error / alert pill.
    Danger,
    /// Purple category pill.
    Purple,
    /// Orange category pill.
    Orange,
}

impl BadgeTone {
    /// Numeric tone tag shared with the C ABI (`0..=6`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            BadgeTone::Neutral => 0,
            BadgeTone::Accent => 1,
            BadgeTone::Success => 2,
            BadgeTone::Warning => 3,
            BadgeTone::Danger => 4,
            BadgeTone::Purple => 5,
            BadgeTone::Orange => 6,
        }
    }
}

/// One semantic badge pill shown on a plugin row (at most 4 per row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RowBadge {
    /// Short label (1-32 bytes).
    pub text: String,
    /// Semantic colour tone (default `"neutral"`).
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: BadgeTone,
    /// Optional semantic token icon name (1-48 ASCII `[a-z0-9._-]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_default_tone(tone: &BadgeTone) -> bool {
    *tone == BadgeTone::Neutral
}

/// Markdown + metadata detail rendered lazily in a split-view right pane when a row is selected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RowDetail {
    /// `CommonMark` body rendered in the split-view pane.
    pub markdown: String,
    /// Optional label/value metadata pairs (at most 32).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metadata: Vec<MetadataEntry>,
}

/// One selectable option inside a list header filter dropdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FilterOption {
    /// Wire value echoed back in `query.filter` (1-128 bytes).
    pub value: String,
    /// Visible label shown in the dropdown (1-128 bytes).
    pub title: String,
}

/// Dropdown or segmented-tab filter configuration shown in the plugin search header.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ListFilter {
    /// Optional placeholder or accessibility label (at most 64 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Selectable options (1-64).
    pub options: Vec<FilterOption>,
    /// Currently selected option `value`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// Presentation style (`"dropdown"` or `"tabs"`).
    #[serde(default, skip_serializing_if = "is_default_filter_style")]
    pub style: FilterStyle,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_default_filter_style(style: &FilterStyle) -> bool {
    *style == FilterStyle::Dropdown
}

/// Rich empty state shown when a query or list page returns zero rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EmptyView {
    /// Heading shown in the empty state (1-128 bytes).
    pub title: String,
    /// Optional supporting explanation (at most 256 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional semantic token icon name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Cursor-based pagination metadata for a query or list page reply.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Pagination {
    /// True when more rows can be loaded by sending `cursor` in the next query.
    #[serde(default)]
    pub has_more: bool,
    /// Opaque pagination token echoed back in `query.cursor` (at most 256 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// Confirmation prompt shown before executing a destructive or sensitive action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ActionConfirm {
    /// Confirmation heading (1-128 bytes).
    pub title: String,
    /// Optional explanatory body (at most 256 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Optional confirm button label (at most 64 bytes; defaults to action title).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
}

/// Optional presentation and confirmation metadata attached to any row or page action.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ActionMeta {
    /// Optional section heading in the Actions panel (at most 64 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// Optional semantic token icon name (1-48 ASCII `[a-z0-9._-]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional custom shortcut string, e.g. `"cmd+shift+c"` or `"ctrl+alt+1"` (core strips reserved keys).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// Optional confirmation dialog shown before performing the action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ActionConfirm>,
}

impl ActionMeta {
    /// True when no optional metadata field is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.section.is_none()
            && self.icon.is_none()
            && self.shortcut.is_none()
            && self.confirm.is_none()
    }
}

/// Visual style of a live plugin toast notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ToastStyle {
    /// Green / completed toast (default).
    #[default]
    Success,
    /// Red / error toast.
    Failure,
    /// In-progress spinner toast (updatable via matching `id`).
    Animated,
}

impl ToastStyle {
    /// Numeric style tag shared with the C ABI (`0 = Success`, `1 = Failure`, `2 = Animated`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            ToastStyle::Success => 0,
            ToastStyle::Failure => 1,
            ToastStyle::Animated => 2,
        }
    }
}

/// `toast` notification params: non-blocking launcher toast that can be updated in place by `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ToastParams {
    /// Optional client id so a subsequent `toast` updates the existing toast (e.g. `animated` -> `success`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Visual style (`"success"`, `"failure"`, or `"animated"`).
    #[serde(default, skip_serializing_if = "is_default_toast_style")]
    pub style: ToastStyle,
    /// Short heading (1-128 bytes).
    pub title: String,
    /// Optional secondary line (at most 256 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_default_toast_style(style: &ToastStyle) -> bool {
    *style == ToastStyle::Success
}

/// `hud` notification params: brief floating HUD shown even after the launcher hides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HudParams {
    /// Short confirmation text (1-128 bytes).
    pub title: String,
    /// Optional semantic token icon name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// True when `name` is a valid semantic token icon name (`1..=48` ASCII `[a-z0-9._-]`).
#[must_use]
pub fn icon_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= ICON_NAME_BYTES
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

/// Normalizes an optional semantic token icon name, dropping invalid values.
#[must_use]
pub fn clean_icon_name(icon: Option<String>) -> Option<String> {
    icon.and_then(|s| {
        let trimmed = s.trim();
        icon_name_ok(trimmed).then(|| trimmed.to_owned())
    })
}

/// Normalizes an optional single-line string, trimming control chars and cutting to `max` bytes.
#[must_use]
pub fn clean_line(text: Option<String>, max: usize) -> Option<String> {
    let mut s = text?.replace(['\r', '\n', '\0'], " ");
    let trimmed = s.trim().to_owned();
    if trimmed.is_empty() {
        return None;
    }
    s = trimmed;
    cut(&mut s, max);
    Some(s)
}

/// Sanitizes up to `BADGES_PER_ROW` badges, dropping empty labels and invalid icon names.
#[must_use]
pub fn check_badges(badges: Vec<RowBadge>) -> Vec<RowBadge> {
    let mut out = Vec::new();
    for badge in badges {
        if out.len() >= BADGES_PER_ROW {
            break;
        }
        let Some(text) = clean_line(Some(badge.text), BADGE_TEXT_BYTES) else {
            continue;
        };
        out.push(RowBadge {
            text,
            tone: badge.tone,
            icon: clean_icon_name(badge.icon),
        });
    }
    out
}

/// Sanitizes a row's optional split-view detail payload.
#[must_use]
pub fn check_row_detail(detail: Option<RowDetail>) -> Option<RowDetail> {
    let detail = detail?;
    let mut markdown = detail.markdown;
    if markdown.len() > 256 * 1024 {
        cut(&mut markdown, 256 * 1024);
    }
    let mut metadata = Vec::new();
    for entry in detail.metadata.into_iter().take(METADATA_ENTRIES) {
        let Some(label) = clean_line(Some(entry.label), 64) else {
            continue;
        };
        let text = clean_line(entry.text, 1024);
        let url = entry.url.filter(|u| url_ok(u));
        if text.is_none() && url.is_none() {
            continue;
        }
        metadata.push(MetadataEntry { label, text, url });
    }
    if markdown.trim().is_empty() && metadata.is_empty() {
        return None;
    }
    Some(RowDetail { markdown, metadata })
}

/// Sanitizes a list filter dropdown configuration.
#[must_use]
pub fn check_list_filter(filter: Option<ListFilter>) -> Option<ListFilter> {
    let filter = filter?;
    let mut options = Vec::new();
    for opt in filter.options.into_iter().take(FILTER_OPTIONS) {
        let Some(value) = clean_line(Some(opt.value), 128) else {
            continue;
        };
        let Some(title) = clean_line(Some(opt.title), 128) else {
            continue;
        };
        if options.iter().any(|o: &FilterOption| o.value == value) {
            continue;
        }
        options.push(FilterOption { value, title });
    }
    if options.is_empty() {
        return None;
    }
    let placeholder = clean_line(filter.placeholder, 64);
    let selected =
        clean_line(filter.selected, 128).filter(|sel| options.iter().any(|o| o.value == *sel));
    Some(ListFilter {
        placeholder,
        options,
        selected,
        style: filter.style,
    })
}

/// Sanitizes up to `FILTER_GROUPS` multi-filter header groups.
#[must_use]
pub fn check_list_filters(filters: Vec<ListFilter>) -> Vec<ListFilter> {
    filters
        .into_iter()
        .take(FILTER_GROUPS)
        .filter_map(|f| check_list_filter(Some(f)))
        .collect()
}

/// Sanitizes an optional empty-view payload.
#[must_use]
pub fn check_empty_view(empty: Option<EmptyView>) -> Option<EmptyView> {
    let empty = empty?;
    let title = clean_line(Some(empty.title), 128)?;
    Some(EmptyView {
        title,
        description: clean_line(empty.description, 256),
        icon: clean_icon_name(empty.icon),
    })
}

/// Sanitizes optional pagination metadata.
#[must_use]
pub fn check_pagination(pagination: Option<Pagination>) -> Option<Pagination> {
    let pagination = pagination?;
    let cursor = clean_line(pagination.cursor, CURSOR_BYTES);
    if !pagination.has_more && cursor.is_none() {
        return None;
    }
    Some(Pagination {
        has_more: pagination.has_more,
        cursor,
    })
}

/// Sanitizes optional section/icon/shortcut/confirm metadata on an action.
pub fn clean_action_meta(meta: &mut ActionMeta) {
    meta.section = clean_line(meta.section.take(), SECTION_NAME_BYTES);
    meta.icon = clean_icon_name(meta.icon.take());
    meta.shortcut = clean_line(meta.shortcut.take(), 32);
    meta.confirm = meta.confirm.take().and_then(|c| {
        let title = clean_line(Some(c.title), 128)?;
        Some(ActionConfirm {
            title,
            message: clean_line(c.message, CONFIRM_TEXT_BYTES),
            primary: clean_line(c.primary, 64),
        })
    });
}

/// Sanitizes incoming `toast` notification parameters, returning `None` if title is empty.
#[must_use]
pub fn check_toast(params: ToastParams) -> Option<ToastParams> {
    let title = clean_line(Some(params.title), TOAST_TITLE_BYTES)?;
    Some(ToastParams {
        id: clean_line(params.id, TOAST_ID_BYTES),
        style: params.style,
        title,
        message: clean_line(params.message, TOAST_MESSAGE_BYTES),
    })
}

/// Sanitizes incoming `hud` notification parameters, returning `None` if title is empty.
#[must_use]
pub fn check_hud(params: HudParams) -> Option<HudParams> {
    let title = clean_line(Some(params.title), HUD_TITLE_BYTES)?;
    Some(HudParams {
        title,
        icon: clean_icon_name(params.icon),
    })
}

/// Cuts an optional `hud` return string on `ActionResult` / `SubmitResult`.
#[must_use]
pub fn check_hud_text(hud: Option<String>) -> Option<String> {
    clean_line(hud, HUD_TITLE_BYTES)
}

/// Sanitizes a row section heading.
#[must_use]
pub fn check_section(section: Option<String>) -> Option<String> {
    clean_line(section, SECTION_NAME_BYTES)
}

/// Cuts a plain text field to `TEXT_BYTES` if needed.
pub fn cut_text(text: &mut String) {
    cut(text, TEXT_BYTES);
}

/// Primary KPI metric payload attached to a row on a dashboard or hero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RowMetric {
    /// Primary formatted metric value (1-64 bytes, e.g. `"412.6 Mbps"`).
    pub value: String,
    /// Optional completion or gauge ratio in `0.0..=1.0`, normalized to `0..=1000` permille in core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    /// Semantic colour tone (default `"neutral"`).
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: BadgeTone,
    /// Optional numeric trend series (at most 32 finite points, normalized to `0..=1000` in core).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<f64>,
}

/// Sanitized and core-normalized metric stored on [`crate::row::CheckedRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedRowMetric {
    /// Cleaned metric value (1-64 bytes).
    pub value: String,
    /// Optional progress in permille (`0..=1000`).
    pub progress_permille: Option<u32>,
    /// Semantic colour tone.
    pub tone: BadgeTone,
    /// Normalized sparkline points (`0..=1000`, at most 32).
    pub sparkline: Vec<u16>,
}

/// Sanitizes an optional [`RowMetric`], clamping `progress` to `0..=1000` permille and
/// normalizing up to `SPARKLINE_POINTS` finite `series` samples into `0..=1000`.
#[must_use]
pub fn check_row_metric(metric: Option<RowMetric>) -> Option<CheckedRowMetric> {
    let metric = metric?;
    let value = clean_line(Some(metric.value), METRIC_VALUE_BYTES)?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0.0..=1.0 then multiplied by 1000.0"
    )]
    let progress_permille = metric
        .progress
        .filter(|p| p.is_finite())
        .map(|p| (p.clamp(0.0, 1.0) * 1000.0).round() as u32);
    let sparkline = normalize_sparkline(&metric.series);
    Some(CheckedRowMetric {
        value,
        progress_permille,
        tone: metric.tone,
        sparkline,
    })
}

/// Normalizes up to `SPARKLINE_POINTS` finite samples into `0..=1000` integer points.
#[must_use]
pub fn normalize_sparkline(raw: &[f64]) -> Vec<u16> {
    let finite: Vec<f64> = raw
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .take(SPARKLINE_POINTS)
        .collect();
    if finite.is_empty() {
        return Vec::new();
    }
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &v in &finite {
        if v < min_v {
            min_v = v;
        }
        if v > max_v {
            max_v = v;
        }
    }
    let span = max_v - min_v;
    if !span.is_finite() || span <= f64::EPSILON {
        let flat = if max_v > 0.0 { 500 } else { 0 };
        return vec![flat; finite.len()];
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0.0..=1.0 then multiplied by 1000.0"
    )]
    finite
        .into_iter()
        .map(|v| (((v - min_v) / span).clamp(0.0, 1.0) * 1000.0).round() as u16)
        .collect()
}

/// Validates and canonicalizes an optional hex colour (`#RGB` or `#RRGGBB`) to uppercase `#RRGGBB`.
#[must_use]
pub fn clean_hex_color(raw: Option<String>) -> Option<String> {
    let trimmed = raw?.trim().to_owned();
    let hex = trimmed.strip_prefix('#')?;
    if !hex.is_ascii() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let b = hex.as_bytes();
            let mut out = String::with_capacity(7);
            out.push('#');
            for &ch in b {
                let upper = ch.to_ascii_uppercase() as char;
                out.push(upper);
                out.push(upper);
            }
            Some(out)
        }
        6 => Some(format!("#{}", hex.to_ascii_uppercase())),
        _ => None,
    }
}

/// Computes W3C WCAG 2.1 relative luminance for a canonical `#RRGGBB` swatch colour and returns
/// `true` when light ink (`#FFFFFF`) provides higher contrast than dark ink (`#000000`).
#[must_use]
pub fn hex_color_needs_light_ink(hex: &str) -> bool {
    let Some(digits) = hex.strip_prefix('#') else {
        return true;
    };
    if digits.len() != 6 {
        return true;
    }
    let Ok(r) = u8::from_str_radix(&digits[0..2], 16) else {
        return true;
    };
    let Ok(g) = u8::from_str_radix(&digits[2..4], 16) else {
        return true;
    };
    let Ok(b) = u8::from_str_radix(&digits[4..6], 16) else {
        return true;
    };
    let lum = 0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b);
    let contrast_white = 1.05 / (lum + 0.05);
    let contrast_black = (lum + 0.05) / 0.05;
    contrast_white >= contrast_black
}

fn srgb_to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Sanitizes an optional grid glyph symbol (1-16 UTF-8 bytes, single line, no control chars).
#[must_use]
pub fn clean_glyph(raw: Option<String>) -> Option<String> {
    clean_line(raw, GLYPH_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_metric_clamps_progress_and_normalizes_sparkline() {
        let checked = check_row_metric(Some(RowMetric {
            value: " 412.6 Mbps\n".to_owned(),
            progress: Some(1.4),
            tone: BadgeTone::Success,
            series: vec![10.0, f64::NAN, 20.0, 30.0, f64::INFINITY],
        }))
        .expect("valid metric");
        assert_eq!(checked.value, "412.6 Mbps");
        assert_eq!(checked.progress_permille, Some(1000));
        assert_eq!(checked.tone, BadgeTone::Success);
        assert_eq!(checked.sparkline, vec![0, 500, 1000]);

        let neg = check_row_metric(Some(RowMetric {
            value: "0 ms".to_owned(),
            progress: Some(-0.5),
            tone: BadgeTone::Neutral,
            series: vec![5.0, 5.0, 5.0],
        }))
        .expect("negative clamped");
        assert_eq!(neg.progress_permille, Some(0));
        assert_eq!(neg.sparkline, vec![500, 500, 500]);

        let zero_flat = normalize_sparkline(&[0.0, 0.0]);
        assert_eq!(zero_flat, vec![0, 0]);

        let long_series: Vec<f64> = (0..64).map(f64::from).collect();
        assert_eq!(normalize_sparkline(&long_series).len(), SPARKLINE_POINTS);

        assert!(
            check_row_metric(Some(RowMetric {
                value: "   ".to_owned(),
                progress: None,
                tone: BadgeTone::Neutral,
                series: Vec::new(),
            }))
            .is_none()
        );
    }

    #[test]
    fn hex_color_canonicalizes_and_computes_wcag_ink() {
        assert_eq!(
            clean_hex_color(Some("#abc".to_owned())),
            Some("#AABBCC".to_owned())
        );
        assert_eq!(
            clean_hex_color(Some(" #f43f5e ".to_owned())),
            Some("#F43F5E".to_owned())
        );
        assert_eq!(clean_hex_color(Some("123456".to_owned())), None);
        assert_eq!(clean_hex_color(Some("#12345".to_owned())), None);
        assert_eq!(clean_hex_color(Some("#ZZZZZZ".to_owned())), None);

        assert!(hex_color_needs_light_ink("#000000"));
        assert!(!hex_color_needs_light_ink("#FFFFFF"));
        assert!(hex_color_needs_light_ink("#1E3A8A"));
        assert!(!hex_color_needs_light_ink("#FFF1F2"));
        assert!(!hex_color_needs_light_ink("#FDE047"));
    }

    #[test]
    fn glyph_sanitizes_and_caps_bytes() {
        assert_eq!(clean_glyph(Some(" ⌘ ".to_owned())), Some("⌘".to_owned()));
        assert_eq!(clean_glyph(Some("   \n".to_owned())), None);
        let long = "😀".repeat(10);
        let cleaned = clean_glyph(Some(long)).expect("truncated glyph");
        assert!(cleaned.len() <= GLYPH_BYTES);
    }
}
