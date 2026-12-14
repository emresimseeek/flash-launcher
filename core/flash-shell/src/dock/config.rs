//! The dock settings Flash.exe sends in `config`, read leniently: a missing, mistyped or out of
//! range field keeps its default, so a newer or older host never stops the dock.
//!
//! Shape (`settings` of the `config` message):
//! `{"dock": {"enabled", "edge", "monitors", "icon_size", "spacing", "magnify", "magnification",
//! "auto_hide", "reserve", "hide_taskbar", "recycle_bin", "glass", "glass_opacity",
//! "pins": [{"target", "match", "label", "icon"}], "stacks": [path]},
//! "theme": {"dark", "transparency"}}`.

use serde_json::Value;

use crate::glass::math::{DEFAULT_OPACITY, SurfaceMode};

/// The screen edge the dock sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Edge {
    /// Across the bottom.
    #[default]
    Bottom,
    /// Down the left side.
    Left,
    /// Down the right side.
    Right,
}

impl Edge {
    /// Whether the icons run in a row (bottom) rather than a column.
    #[must_use]
    pub fn horizontal(self) -> bool {
        self == Self::Bottom
    }
}

/// Which monitors show a dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonitorMode {
    /// The primary monitor only.
    #[default]
    Primary,
    /// Every monitor.
    All,
    /// The monitor the pointer was last on.
    Cursor,
}

/// When the dock slides away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoHide {
    /// Always shown.
    #[default]
    Never,
    /// Hidden while a window covers its strip; the pointer at the edge brings it back.
    Smart,
    /// Hidden until the pointer touches the edge.
    Always,
}

/// A pinned app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// What opening it starts: a program, a shortcut or `shell:AppsFolder\<app id>`.
    pub target: String,
    /// The lower-case app id or program path its windows carry.
    pub key: String,
    /// The name shown on hover.
    pub label: String,
    /// An icon file (PNG) Flash already drew for the app, if any.
    pub icon: Option<String>,
}

/// The dock's settings.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the host's independent switches"
)]
pub struct DockConfig {
    /// Whether the dock shows.
    pub enabled: bool,
    /// The edge it sits on.
    pub edge: Edge,
    /// The monitors it shows on.
    pub monitors: MonitorMode,
    /// Icon size in DIPs.
    pub icon_size: f32,
    /// Gap between icons in DIPs.
    pub spacing: f32,
    /// How much the icon under the pointer grows (0 = no magnification).
    pub magnification: f32,
    /// When it slides away.
    pub auto_hide: AutoHide,
    /// Whether an always-shown dock reserves its strip of the work area.
    pub reserve: bool,
    /// Whether the Windows taskbar is hidden while the dock shows.
    pub hide_taskbar: bool,
    /// Whether the Recycle Bin sits at the end.
    pub recycle_bin: bool,
    /// The surface fill.
    pub glass: SurfaceMode,
    /// The glass tint cover, 0..1.
    pub glass_opacity: f32,
    /// Pinned apps in order.
    pub pins: Vec<Pin>,
    /// Folder stacks in order.
    pub stacks: Vec<String>,
}

/// Icon size bounds and default (DIPs).
pub const ICON_SIZE: (f32, f32, f32) = (36.0_f32, 44.0, 64.0);
/// The widest gap between icons (DIPs).
pub const SPACING_MAX: f32 = 16.0;
/// The default gap between icons (DIPs).
pub const SPACING: f32 = 8.0;
/// The default and largest magnification.
pub const MAGNIFICATION: (f32, f32) = (0.32_f32, 0.65);

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: Edge::Bottom,
            monitors: MonitorMode::Primary,
            icon_size: ICON_SIZE.1,
            spacing: SPACING,
            magnification: MAGNIFICATION.0,
            auto_hide: AutoHide::Never,
            reserve: false,
            hide_taskbar: false,
            recycle_bin: true,
            glass: SurfaceMode::Glass,
            glass_opacity: DEFAULT_OPACITY,
            pins: Vec::new(),
            stacks: Vec::new(),
        }
    }
}

/// The appearance Flash.exe resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Theme {
    /// Whether the dark theme is in effect; `None` follows the system (taskbar) theme.
    pub dark: Option<bool>,
    /// Windows' transparency switch; `None` lets the helper read it itself.
    pub transparency: Option<bool>,
}

/// Everything the shell surfaces need from one `config`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShellConfig {
    /// The dock.
    pub dock: DockConfig,
    /// The appearance.
    pub theme: Theme,
}

impl ShellConfig {
    /// Reads `settings`; anything unusable keeps its default.
    #[must_use]
    pub fn read(settings: &Value) -> Self {
        Self {
            dock: settings
                .get("dock")
                .map_or_else(DockConfig::default, read_dock),
            theme: settings
                .get("theme")
                .map_or_else(Theme::default, read_theme),
        }
    }
}

fn read_theme(v: &Value) -> Theme {
    Theme {
        dark: flag(v, "dark"),
        transparency: flag(v, "transparency"),
    }
}

fn read_dock(v: &Value) -> DockConfig {
    let d = DockConfig::default();
    DockConfig {
        enabled: flag(v, "enabled").unwrap_or(d.enabled),
        edge: match text(v, "edge") {
            Some("Left") => Edge::Left,
            Some("Right") => Edge::Right,
            _ => Edge::Bottom,
        },
        monitors: match text(v, "monitors") {
            Some("All") => MonitorMode::All,
            Some("Cursor") => MonitorMode::Cursor,
            _ => MonitorMode::Primary,
        },
        icon_size: number(v, "icon_size", d.icon_size).clamp(ICON_SIZE.0, ICON_SIZE.2),
        spacing: number(v, "spacing", d.spacing).clamp(0.0, SPACING_MAX),
        magnification: if flag(v, "magnify").unwrap_or(true) {
            number(v, "magnification", d.magnification).clamp(0.0, MAGNIFICATION.1)
        } else {
            0.0
        },
        auto_hide: match text(v, "auto_hide") {
            Some("Smart") => AutoHide::Smart,
            Some("Always") => AutoHide::Always,
            _ => AutoHide::Never,
        },
        reserve: flag(v, "reserve").unwrap_or(d.reserve),
        hide_taskbar: flag(v, "hide_taskbar").unwrap_or(d.hide_taskbar),
        recycle_bin: flag(v, "recycle_bin").unwrap_or(d.recycle_bin),
        glass: match text(v, "glass") {
            Some("Solid" | "solid") => SurfaceMode::Solid,
            Some("TrueBlack" | "true_black") => SurfaceMode::TrueBlack,
            _ => SurfaceMode::Glass,
        },
        glass_opacity: number(v, "glass_opacity", d.glass_opacity).clamp(0.0, 1.0),
        pins: read_pins(v),
        stacks: read_stacks(v),
    }
}

fn read_pins(v: &Value) -> Vec<Pin> {
    let mut pins: Vec<Pin> = Vec::new();
    let icons = v.get("icons");
    for item in v
        .get("pins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(target) = text(item, "target").filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        let key = normalize(text(item, "match").unwrap_or(target));
        if key.is_empty() || pins.iter().any(|p| p.key == key) {
            continue;
        }
        let icon = text(item, "icon")
            .or_else(|| icons.and_then(|i| text(i, &key)))
            .filter(|p| !p.is_empty())
            .map(str::to_owned);
        pins.push(Pin {
            target: target.to_owned(),
            label: text(item, "label").unwrap_or_default().to_owned(),
            key,
            icon,
        });
    }
    pins
}

fn read_stacks(v: &Value) -> Vec<String> {
    let mut stacks: Vec<String> = Vec::new();
    for item in v
        .get("stacks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(path) = item.as_str().filter(|p| !p.trim().is_empty())
            && !stacks.iter().any(|s| s.eq_ignore_ascii_case(path))
        {
            stacks.push(path.to_owned());
        }
    }
    stacks
}

/// The key form of an app id or program path: trimmed and lower case.
#[must_use]
pub fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}

fn text<'a>(v: &'a Value, name: &str) -> Option<&'a str> {
    v.get(name).and_then(Value::as_str)
}

fn flag(v: &Value, name: &str) -> Option<bool> {
    v.get(name).and_then(Value::as_bool)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "settings numbers are small; f32 is the drawing precision"
)]
fn number(v: &Value, name: &str, fallback: f32) -> f32 {
    v.get(name)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map_or(fallback, |n| n as f32)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
