//! The dock settings Flash.exe sends in `config`, read leniently: a missing, mistyped or out of
//! range field keeps its default, so a newer or older host never stops the dock.
//!
//! Shape (`settings` of the `config` message):
//! `{"dock": {"enabled", "edge", "monitors", "icon_size", "spacing", "magnify", "magnification",
//! "auto_hide", "reserve", "hide_taskbar", "recycle_bin", "glass", "glass_opacity",
//! "pins": [{"target", "match", "label", "icon"}], "stacks": [path], "start_button",
//! "file_explorer_button", "search_button", "task_view_button", "show_desktop_button",
//! "search_opens", "icon_animation",
//! "effects": {"mouseover", "launch", "restore", "attention"}, "genie"},
//! "theme": {"dark", "transparency"}, "island": {..}, "top_bar": {..}}` (the last two are read by
//! `island::config` and `topbar::config`).

use serde_json::Value;

use super::effects::{Effect, Preset, Spec, Trigger};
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
    Primary,
    /// Every monitor, each with its own dock.
    #[default]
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

/// Which shell buttons the dock carries; each is its own switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one independent switch per button"
)]
pub struct Buttons {
    /// Start.
    pub start: bool,
    /// File Explorer.
    pub file_explorer: bool,
    /// Search.
    pub search: bool,
    /// Task View.
    pub task_view: bool,
    /// Show Desktop, at the far end.
    pub show_desktop: bool,
    /// System tray popover button, at the far end.
    pub tray: bool,
}

impl Buttons {
    /// No buttons.
    pub const NONE: Self = Self {
        start: false,
        file_explorer: false,
        search: false,
        task_view: false,
        show_desktop: false,
        tray: false,
    };
}

/// What the Search button opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchTarget {
    /// Flash's launcher.
    #[default]
    Flash,
    /// Windows Search.
    Windows,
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
    /// Whether the Windows taskbar is hidden while the dock shows (on unless the host says no).
    pub hide_taskbar: bool,
    /// Whether touching the bottom-right corner peeks the native Windows taskbar (default off).
    pub tray_peek: bool,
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
    /// The shell buttons.
    pub buttons: Buttons,
    /// What the Search button opens.
    pub search: SearchTarget,
    /// The effect set.
    pub animation: Preset,
    /// The effect per trigger (the preset with any per-event choice applied), in
    /// [`Trigger::ALL`] order.
    pub effects: [Spec; 4],
    /// Whether minimizing to and restoring from the dock plays the genie effect.
    pub genie: bool,
}

impl DockConfig {
    /// The effect `trigger` plays.
    #[must_use]
    pub fn effect(&self, trigger: Trigger) -> Spec {
        Trigger::ALL
            .iter()
            .position(|t| *t == trigger)
            .and_then(|i| self.effects.get(i).copied())
            .unwrap_or(Spec::NONE)
    }
}

/// Icon size bounds and default (DIPs): Compact (28, a taskbar-height pill) is the default and
/// Extra large (44) the largest; any value snaps to the nearest size (`layout::profile`).
pub const ICON_SIZE: (f32, f32, f32) = (28.0_f32, 28.0, 44.0);
/// The widest gap between icons (DIPs).
pub const SPACING_MAX: f32 = 16.0;
/// The default gap between icons (DIPs).
pub const SPACING: f32 = 8.0;
/// The default and largest magnification.
pub const MAGNIFICATION: (f32, f32) = (0.42_f32, 0.65);

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: Edge::Bottom,
            monitors: MonitorMode::All,
            icon_size: ICON_SIZE.1,
            spacing: SPACING,
            magnification: MAGNIFICATION.0,
            auto_hide: AutoHide::Never,
            reserve: true,
            hide_taskbar: true,
            tray_peek: false,
            recycle_bin: true,
            glass: SurfaceMode::Glass,
            glass_opacity: DEFAULT_OPACITY,
            pins: Vec::new(),
            stacks: Vec::new(),
            buttons: Buttons::NONE,
            search: SearchTarget::Flash,
            animation: Preset::Subtle,
            effects: Trigger::ALL.map(|t| Preset::Subtle.spec(t)),
            genie: false,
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
    /// Flash's accent colour (`"#RRGGBB"` on the wire), so the shell matches the app's theme;
    /// `None` keeps the shell's own warm pearl.
    pub accent: Option<[u8; 3]>,
}

/// Everything the shell surfaces need from one `config`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShellConfig {
    /// The island's settings.
    pub island: crate::island::config::IslandConfig,
    /// The top bar's settings.
    pub top_bar: crate::topbar::config::TopBarConfig,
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
            island: settings.get("island").map_or_else(
                crate::island::config::IslandConfig::default,
                crate::island::config::IslandConfig::read,
            ),
            top_bar: settings.get("top_bar").map_or_else(
                crate::topbar::config::TopBarConfig::default,
                crate::topbar::config::TopBarConfig::read,
            ),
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
        accent: text(v, "accent").and_then(hex_rgb),
    }
}

/// `"#RRGGBB"` as its three bytes.
#[must_use]
pub fn hex_rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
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
            Some("Primary") => MonitorMode::Primary,
            Some("Cursor" | "Active") => MonitorMode::Cursor,
            _ => MonitorMode::All,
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
        tray_peek: flag(v, "tray_peek").unwrap_or(d.tray_peek),
        recycle_bin: flag(v, "recycle_bin").unwrap_or(d.recycle_bin),
        glass: match text(v, "glass") {
            Some("Solid" | "solid") => SurfaceMode::Solid,
            Some("TrueBlack" | "true_black") => SurfaceMode::TrueBlack,
            _ => SurfaceMode::Glass,
        },
        glass_opacity: number(v, "glass_opacity", d.glass_opacity).clamp(0.0, 1.0),
        pins: read_pins(v),
        stacks: read_stacks(v),
        buttons: Buttons {
            start: flag(v, "start_button").unwrap_or(d.buttons.start),
            file_explorer: flag(v, "file_explorer_button").unwrap_or(d.buttons.file_explorer),
            search: flag(v, "search_button").unwrap_or(d.buttons.search),
            task_view: flag(v, "task_view_button").unwrap_or(d.buttons.task_view),
            show_desktop: flag(v, "show_desktop_button").unwrap_or(d.buttons.show_desktop),
            tray: flag(v, "tray_button").unwrap_or(d.buttons.tray),
        },
        search: match text(v, "search_opens") {
            Some("Windows" | "WindowsSearch") => SearchTarget::Windows,
            _ => SearchTarget::Flash,
        },
        animation: read_preset(v),
        effects: read_effects(v),
        genie: flag(v, "genie").unwrap_or(d.genie),
    }
}

fn read_preset(v: &Value) -> Preset {
    match text(v, "icon_animation") {
        Some("Playful") => Preset::Playful,
        Some("Off") => Preset::Off,
        _ => Preset::Subtle,
    }
}

// A per-event choice keeps the preset's timing, or a plain half second when the preset has none.
fn read_effects(v: &Value) -> [Spec; 4] {
    let preset = read_preset(v);
    let picks = v.get("effects");
    Trigger::ALL.map(|t| {
        let base = preset.spec(t);
        let name = match t {
            Trigger::Mouseover => "mouseover",
            Trigger::Launch => "launch",
            Trigger::Restore => "restore",
            Trigger::Attention => "attention",
        };
        match picks.and_then(|p| text(p, name)).and_then(Effect::parse) {
            None => base,
            Some(Effect::None) => Spec::NONE,
            Some(effect) if base.effect == Effect::None => Spec::new(effect, 0.5, 1.0, 1),
            Some(effect) => Spec { effect, ..base },
        }
    })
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

pub(crate) fn text<'a>(v: &'a Value, name: &str) -> Option<&'a str> {
    v.get(name).and_then(Value::as_str)
}

pub(crate) fn flag(v: &Value, name: &str) -> Option<bool> {
    v.get(name).and_then(Value::as_bool)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "settings numbers are small; f32 is the drawing precision"
)]
pub(crate) fn number(v: &Value, name: &str, fallback: f32) -> f32 {
    v.get(name)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map_or(fallback, |n| n as f32)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
