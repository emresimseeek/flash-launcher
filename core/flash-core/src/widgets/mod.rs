//! Opt-in Root Search Widgets subsystem (`[widgets] enabled = false` by default).
//!
//! Pure Rust (`#![forbid(unsafe_code)]`) aggregator and 12-column responsive Bento layout engine
//! reading live state from Calendar, Now Playing, Timers, Notes & Tasks, Clipboard, Flash AI,
//! and installed plugin summaries with zero overhead when disabled.

pub mod cards;
mod cards_live;
pub mod layout;
pub mod snapshot;
#[cfg(test)]
mod tests;

pub use cards::is_sensitive_or_concealed_clip;
pub use layout::{
    BENTO_COLUMNS, BentoLayout, BentoSlot, MAX_GRID_ROWS, MIN_CARD_SPAN, ShortcutDisplayMode,
    WidgetLayoutMode, WidgetSize, compute_bento_layout,
};
pub use snapshot::{
    WidgetActionOutcome, WidgetCard, WidgetClipItem, WidgetHourlyPoint, WidgetInlineAction,
    WidgetInputs, WidgetSystemInput, WidgetWeatherInput, WidgetsSnapshot, build_widgets_snapshot,
    route_widget_action,
};
