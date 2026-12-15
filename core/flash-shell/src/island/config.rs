//! The island settings Flash.exe sends in `config`, read leniently like the dock's.
//!
//! Shape (`settings.island` of the `config` message): `{"enabled", "hide_idle", "hover_expand",
//! "ambient"}`.

use serde_json::Value;

use crate::dock::config::flag;

/// The island's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the host's independent switches"
)]
pub struct IslandConfig {
    /// Whether the island shows.
    pub enabled: bool,
    /// Whether it hides while nothing runs (otherwise a small Flash pill rests at the top).
    pub hide_idle: bool,
    /// Whether resting the pointer on it opens the detail card.
    pub hover_expand: bool,
    /// Whether a faint warm pearl sheen sits behind it while something runs.
    pub ambient: bool,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            hide_idle: false,
            hover_expand: true,
            ambient: true,
        }
    }
}

impl IslandConfig {
    /// Reads the `island` object; anything missing keeps its default.
    #[must_use]
    pub fn read(v: &Value) -> Self {
        let d = Self::default();
        Self {
            enabled: flag(v, "enabled").unwrap_or(d.enabled),
            hide_idle: flag(v, "hide_idle").unwrap_or(d.hide_idle),
            hover_expand: flag(v, "hover_expand").unwrap_or(d.hover_expand),
            ambient: flag(v, "ambient").unwrap_or(d.ambient),
        }
    }
}
