//! Pure-Rust 12-column responsive Bento layout engine for Root Search Widgets.
//!
//! Solves both single-row Strip (`"strip"`) and two-row Bento Grid (`"grid"`) layouts with
//! per-widget sizes (`compact`, `medium`, `wide`), smart default sizes per widget kind, and
//! auto-fill row stretching so every populated row sums to exactly 12 columns with zero orphan
//! right-edge voids and zero silent overflow clipping.

use serde::{Deserialize, Serialize};

/// Total logical columns in every Root Search widget row.
pub const BENTO_COLUMNS: u8 = 12;

/// Minimum column span any widget card may receive (4 cards across a 12-column row).
pub const MIN_CARD_SPAN: u8 = 3;

/// Maximum rows visible per page in Bento Grid mode.
pub const MAX_GRID_ROWS: u8 = 2;

/// User-selectable or kind-default size tier for a widget card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetSize {
    /// Compact (`S`): nominal 3 columns (up to 4 across a 12-column row).
    Compact,
    /// Medium (`M`): nominal 6 columns (2 across, or 3 across as `4 + 4 + 4`).
    #[default]
    Medium,
    /// Wide (`W`): nominal 12 columns (full row width).
    Wide,
}

impl WidgetSize {
    /// Canonical lowercase wire name (`"compact"`, `"medium"`, or `"wide"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Medium => "medium",
            Self::Wide => "wide",
        }
    }

    /// Parses a wire size string (`"compact"`, `"medium"`, or `"wide"`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "compact" => Some(Self::Compact),
            "medium" => Some(Self::Medium),
            "wide" => Some(Self::Wide),
            _ => None,
        }
    }

    /// Nominal target column count on a 12-column grid before row normalization.
    #[must_use]
    pub const fn nominal_cols(self) -> u8 {
        match self {
            Self::Compact => 3,
            Self::Medium => 6,
            Self::Wide => 12,
        }
    }

    /// Smart default size tier for a widget kind when the user has not set an explicit override.
    #[must_use]
    pub fn default_for_kind(kind: &str) -> Self {
        match kind {
            "now_playing" | "next_event" | "weather" | "system_monitor" | "world_clock"
            | "pinned_notes" => Self::Medium,
            _ => Self::Compact,
        }
    }
}

/// Top-level layout mode for the Root Search widget surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetLayoutMode {
    /// Single horizontal row (paginates horizontally when cards exceed 1 row).
    #[default]
    Strip,
    /// Responsive 2-row Bento Grid (paginates horizontally when cards exceed 2 rows).
    Grid,
}

impl WidgetLayoutMode {
    /// Canonical lowercase wire name (`"strip"` or `"grid"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Strip => "strip",
            Self::Grid => "grid",
        }
    }

    /// Parses a wire layout mode string (`"strip"` or `"grid"`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "strip" => Some(Self::Strip),
            "grid" => Some(Self::Grid),
            _ => None,
        }
    }

    /// Maximum rows displayed on one page in this layout mode.
    #[must_use]
    pub const fn max_rows_per_page(self) -> u8 {
        match self {
            Self::Strip => 1,
            Self::Grid => MAX_GRID_ROWS,
        }
    }
}

/// Display policy for quick-access shortcut keycaps (`1..=9`) on widget cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutDisplayMode {
    /// Hide keycaps at rest so live status pills stay visible; reveal while holding modifier keys.
    #[default]
    OnModifier,
    /// Always render quiet corner keycaps without replacing live status badges.
    Always,
    /// Never render shortcut keycaps (keyboard shortcuts still remain active).
    Off,
}

impl ShortcutDisplayMode {
    /// Canonical lowercase wire name (`"on_modifier"`, `"always"`, or `"off"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OnModifier => "on_modifier",
            Self::Always => "always",
            Self::Off => "off",
        }
    }

    /// Parses a wire shortcut display mode string (`"on_modifier"`, `"always"`, or `"off"`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "on_modifier" => Some(Self::OnModifier),
            "always" => Some(Self::Always),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Computed 12-column Bento placement for one widget card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BentoSlot {
    /// Resolved size tier for this card.
    pub size: WidgetSize,
    /// Number of logical grid columns occupied on its row (`3..=12`).
    pub col_span: u8,
    /// 0-based row index (`0` in strip mode; `0` or `1` in grid mode).
    pub row_index: u8,
    /// 0-based horizontal page index (`0` for the first visible page).
    pub page_index: u8,
}

/// Complete computed Bento layout for an ordered sequence of widget cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BentoLayout {
    /// Per-card placements in the exact same order as the input slice.
    pub slots: Vec<BentoSlot>,
    /// Number of active rows across the layout (`0`, `1`, or `2`).
    pub row_count: u8,
    /// Total horizontal pages (`0` when empty, `1` when all cards fit, `>= 2` when paginated).
    pub page_count: u8,
    /// True when cards span more than one horizontal page (paging controls should be shown).
    pub overflows: bool,
}

/// Solves a 12-column responsive Bento layout for `sizes` in `mode`.
///
/// Guarantees:
/// - Empty input returns `row_count = 0`, `page_count = 0`, `overflows = false`.
/// - Every populated `(page_index, row_index)` sums to exactly [`BENTO_COLUMNS`] (`12`).
/// - Every card receives `col_span` in `3..=12`.
/// - 1, 2, 3, or 4 non-`Wide` cards in Strip mode always fit on 1 row (`page_count = 1`) with
///   zero right-edge orphan voids.
/// - Overflowing sets paginate explicitly (`page_index >= 1`, `overflows = true`) with zero
///   silent clipping.
#[must_use]
pub fn compute_bento_layout(sizes: &[WidgetSize], mode: WidgetLayoutMode) -> BentoLayout {
    if sizes.is_empty() {
        return BentoLayout {
            slots: Vec::new(),
            row_count: 0,
            page_count: 0,
            overflows: false,
        };
    }

    let max_rows = mode.max_rows_per_page();
    let mut slots = Vec::with_capacity(sizes.len());
    let mut cursor = 0_usize;
    let mut page_index = 0_u8;
    let mut row_index = 0_u8;
    let mut max_row_used = 0_u8;

    while cursor < sizes.len() {
        let remaining = &sizes[cursor..];
        let rows_left_on_page = max_rows.saturating_sub(row_index).max(1);
        let take = pack_single_row(remaining, rows_left_on_page);
        let row_slice = &remaining[..take];
        let spans = normalize_row_spans(row_slice);

        for (&size, &col_span) in row_slice.iter().zip(&spans) {
            slots.push(BentoSlot {
                size,
                col_span,
                row_index,
                page_index,
            });
        }
        max_row_used = max_row_used.max(row_index.saturating_add(1));
        cursor += take;

        if cursor < sizes.len() {
            if row_index.saturating_add(1) < max_rows {
                row_index = row_index.saturating_add(1);
            } else {
                row_index = 0;
                page_index = page_index.saturating_add(1);
            }
        }
    }

    let page_count = page_index.saturating_add(1);
    BentoLayout {
        slots,
        row_count: max_row_used,
        page_count,
        overflows: page_count > 1,
    }
}

/// Decides how many leading cards (`1..=4`) from `remaining` belong on the current 12-col row.
fn pack_single_row(remaining: &[WidgetSize], rows_left_on_page: u8) -> usize {
    if remaining[0] == WidgetSize::Wide {
        return 1;
    }

    let non_wide_all = remaining
        .iter()
        .take_while(|&&sz| sz != WidgetSize::Wide)
        .count();
    let max_on_row = usize::from(BENTO_COLUMNS / MIN_CARD_SPAN); // 4
    let non_wide_row = non_wide_all.min(max_on_row);

    let mut nominal_fit = 0_usize;
    let mut used = 0_u8;
    for &sz in &remaining[..non_wide_row] {
        let next = used.saturating_add(sz.nominal_cols());
        if next > BENTO_COLUMNS {
            break;
        }
        used = next;
        nominal_fit += 1;
    }
    let nominal_fit = nominal_fit.max(1);

    if rows_left_on_page <= 1 {
        // Single-row Strip or the final row of a Grid page:
        // Fit 1..=4 non-Wide cards cleanly on one row without orphan overflow.
        if non_wide_all <= max_on_row {
            return non_wide_all;
        }
        // 5+ non-Wide cards: pack 4 if they are compact (nominal_fit == 4), otherwise 3-up.
        return nominal_fit.max(3).min(non_wide_row);
    }

    // Row 0 of a 2-row Grid page: balance across Row 0 and Row 1.
    if non_wide_all == remaining.len() {
        match non_wide_all {
            1..=3 => non_wide_all,
            4 => {
                // Four compact cards pack cleanly in 1 row; mixed/medium 4-up splits 2 + 2.
                if nominal_fit == 4 { 4 } else { 2 }
            }
            5 | 6 => 3, // 3 + 2 or 3 + 3 across 2 balanced rows
            _ => 4,     // 7 -> 4 + 3; 8+ -> 4 + 4 on page 0
        }
    } else {
        // A Wide card appears ahead; pack the leading non-Wide run before it (capped at 4).
        non_wide_row
    }
}

/// Normalizes `row` (length `1..=4`) so every card has `3..=12` cols and the row sums to `12`.
fn normalize_row_spans(row: &[WidgetSize]) -> Vec<u8> {
    let n = row.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![BENTO_COLUMNS];
    }
    if n >= usize::from(BENTO_COLUMNS / MIN_CARD_SPAN) {
        return vec![MIN_CARD_SPAN; n];
    }

    let weights: Vec<u16> = row.iter().map(|s| u16::from(s.nominal_cols())).collect();
    let total_weight: u16 = weights.iter().copied().sum();

    // Fast path 1: all cards have equal nominal weight (e.g. 2xM, 3xM, 2xC, 3xC).
    if weights.iter().all(|&w| w == weights[0]) {
        let even = BENTO_COLUMNS / u8::try_from(n).unwrap_or(1);
        return vec![even; n];
    }

    // Fast path 2: nominal columns already sum cleanly to 12 (e.g. M + C + C = 6 + 3 + 3).
    if total_weight == u16::from(BENTO_COLUMNS) {
        return row.iter().map(|s| s.nominal_cols()).collect();
    }

    // General largest-remainder proportional scaling with MIN_CARD_SPAN lower bound.
    let target = u16::from(BENTO_COLUMNS);
    let mut spans = Vec::with_capacity(n);
    let mut remainders = Vec::with_capacity(n);
    for &w in &weights {
        let scaled = w.saturating_mul(target);
        let raw = u8::try_from(scaled / total_weight).unwrap_or(MIN_CARD_SPAN);
        let rem = scaled % total_weight;
        if raw < MIN_CARD_SPAN {
            spans.push(MIN_CARD_SPAN);
            remainders.push(0_u16);
        } else {
            spans.push(raw);
            remainders.push(rem);
        }
    }

    let mut sum: u8 = spans.iter().copied().sum();
    while sum > BENTO_COLUMNS {
        if let Some((idx, _)) = spans
            .iter()
            .enumerate()
            .filter(|(_, span)| **span > MIN_CARD_SPAN)
            .min_by_key(|&(i, _)| (remainders[i], weights[i], std::cmp::Reverse(i)))
        {
            spans[idx] = spans[idx].saturating_sub(1);
            sum = sum.saturating_sub(1);
        } else {
            break;
        }
    }
    while sum < BENTO_COLUMNS {
        if let Some((idx, _)) = spans.iter().enumerate().max_by_key(|&(i, _)| {
            (
                remainders[i],
                weights[i],
                std::cmp::Reverse(spans[i]),
                std::cmp::Reverse(i),
            )
        }) {
            spans[idx] = spans[idx].saturating_add(1);
            remainders[idx] = 0;
            sum = sum.saturating_add(1);
        } else {
            break;
        }
    }

    spans
}
