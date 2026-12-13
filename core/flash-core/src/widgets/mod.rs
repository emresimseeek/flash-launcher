//! Opt-in Root Search Widgets subsystem (`[widgets] enabled = false` by default).
//!
//! Pure Rust (`#![forbid(unsafe_code)]`) aggregator reading live state from Calendar, Now Playing,
//! Flash Focus, Notes, Flash AI, and optional plugin status slots with zero overhead when disabled.

pub mod snapshot;
#[cfg(test)]
mod tests;

pub use snapshot::{
    WidgetActionOutcome, WidgetCard, WidgetInputs, WidgetsSnapshot, build_widgets_snapshot,
    route_widget_action,
};
