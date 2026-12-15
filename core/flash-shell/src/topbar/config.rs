//! The top bar settings Flash.exe sends in `config`, read leniently.
//!
//! Shape (`settings.top_bar` of the `config` message): `{"enabled", "reserve", "app_name",
//! "chips": {"clock", "calendar", "audio", "brightness", "battery", "network", "telemetry",
//! "weather", "notifications", "privacy", "keep_awake", "wireless_battery"}}`.

use serde_json::Value;

use crate::chips::model::Chip;
use crate::dock::config::flag;

/// The top bar's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopBarConfig {
    /// Whether the bar shows.
    pub enabled: bool,
    /// Whether it keeps its strip out of the work area.
    pub reserve: bool,
    /// Whether the name of the app in front shows beside the Flash mark.
    pub app_name: bool,
    /// The chips that show, in bar order.
    pub chips: Vec<Chip>,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            reserve: false,
            app_name: true,
            chips: Chip::ORDER
                .iter()
                .copied()
                .filter(|c| c.on_by_default())
                .collect(),
        }
    }
}

impl TopBarConfig {
    /// Reads the `top_bar` object; anything missing keeps its default.
    #[must_use]
    pub fn read(v: &Value) -> Self {
        let d = Self::default();
        let picks = v.get("chips");
        let chips = Chip::ORDER
            .iter()
            .copied()
            .filter(|c| {
                picks
                    .and_then(|p| flag(p, c.key()))
                    .unwrap_or_else(|| c.on_by_default())
            })
            .collect();
        Self {
            enabled: flag(v, "enabled").unwrap_or(d.enabled),
            reserve: flag(v, "reserve").unwrap_or(d.reserve),
            app_name: flag(v, "app_name").unwrap_or(d.app_name),
            chips,
        }
    }

    /// Whether `chip` shows.
    #[must_use]
    pub fn shows(&self, chip: Chip) -> bool {
        self.chips.contains(&chip)
    }
}
