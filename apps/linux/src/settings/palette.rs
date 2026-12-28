//! Theme and accent enums plus resolved palette construction from `design/generated/flash_tokens.rs`.

use std::collections::BTreeMap;

use crate::tokens;

/// `ThemeCatalog.swift`: `FlashThemeMode` plus `"system"` (supported by `core` `[ui] theme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    System,
    #[default]
    Default,
    FlashClassic,
    Midnight,
    Sunset,
    Light,
}

impl ThemeChoice {
    pub const DARK_THEMES: &[Self] = &[
        Self::Default,
        Self::FlashClassic,
        Self::Midnight,
        Self::Sunset,
    ];
    pub const LIGHT_THEMES: &[Self] = &[Self::Light];

    pub fn from_setting(raw: &str) -> Self {
        match raw.trim() {
            "system" => Self::System,
            "flash_classic" => Self::FlashClassic,
            "midnight" => Self::Midnight,
            "sunset" => Self::Sunset,
            "light" => Self::Light,
            _ => Self::Default,
        }
    }

    pub const fn as_setting(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Default => "default",
            Self::FlashClassic => "flash_classic",
            Self::Midnight => "midnight",
            Self::Sunset => "sunset",
            Self::Light => "light",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::System => "Follow System",
            Self::Default => "Flash Dark",
            Self::FlashClassic => "Flash Classic",
            Self::Midnight => "Midnight",
            Self::Sunset => "Sunset",
            Self::Light => "Flash Light",
        }
    }

    pub const fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Default | Self::FlashClassic | Self::Midnight | Self::Sunset => true,
        }
    }

    pub const fn resolved(self, system_dark: bool) -> Self {
        match self {
            Self::System => {
                if system_dark {
                    Self::Default
                } else {
                    Self::Light
                }
            }
            other => other,
        }
    }

    pub fn preview_colors(self, system_dark: bool) -> (u32, u32, u32) {
        let p = ResolvedPalette::from_choice(
            self.resolved(system_dark),
            AccentChoice::Default,
            system_dark,
        );
        (p.bg_window, p.accent_fill, p.stroke_control)
    }
}

/// `ThemeCatalog.swift`: `FlashAccentChoice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccentChoice {
    #[default]
    Default,
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Graphite,
}

impl AccentChoice {
    pub const ALL: &[Self] = &[
        Self::Default,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Graphite,
    ];

    pub fn from_setting(raw: &str) -> Self {
        match raw.trim() {
            "blue" => Self::Blue,
            "purple" => Self::Purple,
            "pink" => Self::Pink,
            "red" => Self::Red,
            "orange" => Self::Orange,
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "graphite" => Self::Graphite,
            _ => Self::Default,
        }
    }

    pub const fn as_setting(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Graphite => "graphite",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Graphite => "Graphite",
        }
    }

    pub const fn swatch_rgb(self, theme_accent: u32, dark: bool) -> u32 {
        match self {
            Self::Default => theme_accent,
            Self::Blue => tokens::color::accent_palette::blue::FILL.rgb(dark),
            Self::Purple => tokens::color::accent_palette::purple::FILL.rgb(dark),
            Self::Pink => tokens::color::accent_palette::pink::FILL.rgb(dark),
            Self::Red => tokens::color::accent_palette::red::FILL.rgb(dark),
            Self::Orange => tokens::color::accent_palette::orange::FILL.rgb(dark),
            Self::Yellow => tokens::color::accent_palette::yellow::FILL.rgb(dark),
            Self::Green => tokens::color::accent_palette::green::FILL.rgb(dark),
            Self::Graphite => tokens::color::accent_palette::graphite::FILL.rgb(dark),
        }
    }
}

/// Active resolved colour palette derived from `design/generated/flash_tokens.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedPalette {
    pub dark: bool,
    pub theme: ThemeChoice,
    pub accent: AccentChoice,
    pub accent_fill: u32,
    pub accent_on_fill: u32,
    pub accent_text: u32,
    pub theme_default_accent: u32,
    pub bg_window: u32,
    pub bg_sidebar: u32,
    pub bg_card: u32,
    pub bg_elevated: u32,
    pub fill_hover: u32,
    pub fill_selected: u32,
    pub fill_selected_elevated: u32,
    pub fill_control: u32,
    pub fill_control_pressed: u32,
    pub fill_keycap: u32,
    pub stroke_divider: u32,
    pub stroke_control: u32,
    pub stroke_overlay: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_tertiary: u32,
    pub text_on_selection: u32,
    pub text_on_selection_secondary: u32,
    pub text_on_control_secondary: u32,
    pub status_danger: u32,
    pub status_success: u32,
    pub status_warning: u32,
    pub shadow: u32,
    pub highlight: u32,
    pub sheen: u32,
}

macro_rules! palette_from_mod {
    ($mod:path, $dark:expr, $theme:expr) => {{
        use $mod as p;
        ResolvedPalette {
            dark: $dark,
            theme: $theme,
            accent: AccentChoice::Default,
            accent_fill: p::ACCENT_FILL.rgb($dark),
            accent_on_fill: p::ACCENT_ON_FILL.rgb($dark),
            accent_text: p::ACCENT_TEXT.rgb($dark),
            theme_default_accent: p::ACCENT_FILL.rgb($dark),
            bg_window: p::BG_WINDOW.rgb($dark),
            bg_sidebar: p::BG_SIDEBAR.rgb($dark),
            bg_card: p::BG_CARD.rgb($dark),
            bg_elevated: p::BG_ELEVATED.rgb($dark),
            fill_hover: p::FILL_HOVER.rgb($dark),
            fill_selected: p::FILL_SELECTED.rgb($dark),
            fill_selected_elevated: p::FILL_SELECTED_ELEVATED.rgb($dark),
            fill_control: p::FILL_CONTROL.rgb($dark),
            fill_control_pressed: p::FILL_CONTROL_PRESSED.rgb($dark),
            fill_keycap: p::FILL_KEYCAP.rgb($dark),
            stroke_divider: p::STROKE_DIVIDER.rgb($dark),
            stroke_control: p::STROKE_CONTROL.rgb($dark),
            stroke_overlay: p::STROKE_OVERLAY.rgb($dark),
            text_primary: p::TEXT_PRIMARY.rgb($dark),
            text_secondary: p::TEXT_SECONDARY.rgb($dark),
            text_tertiary: p::TEXT_TERTIARY.rgb($dark),
            text_on_selection: p::TEXT_ON_SELECTION.rgb($dark),
            text_on_selection_secondary: p::TEXT_ON_SELECTION_SECONDARY.rgb($dark),
            text_on_control_secondary: p::TEXT_ON_CONTROL_SECONDARY.rgb($dark),
            status_danger: p::STATUS_DANGER.rgb($dark),
            status_success: p::STATUS_SUCCESS.rgb($dark),
            status_warning: p::STATUS_WARNING.rgb($dark),
            shadow: tokens::color::chrome::SHADOW.rgb(true),
            highlight: tokens::color::chrome::HIGHLIGHT.rgb(true),
            sheen: tokens::color::chrome::SHEEN.rgb(true),
        }
    }};
}

impl ResolvedPalette {
    pub const fn from_choice(theme: ThemeChoice, accent: AccentChoice, system_dark: bool) -> Self {
        let resolved = theme.resolved(system_dark);
        let dark = resolved.is_dark(system_dark);
        let mut p = match resolved {
            ThemeChoice::FlashClassic => {
                palette_from_mod!(tokens::color::theme_palette::flash_classic, true, resolved)
            }
            ThemeChoice::Midnight => {
                palette_from_mod!(tokens::color::theme_palette::midnight, true, resolved)
            }
            ThemeChoice::Sunset => {
                palette_from_mod!(tokens::color::theme_palette::sunset, true, resolved)
            }
            ThemeChoice::Light => {
                palette_from_mod!(tokens::color::theme_palette::flash_light, false, resolved)
            }
            ThemeChoice::Default | ThemeChoice::System => ResolvedPalette {
                dark,
                theme: resolved,
                accent: AccentChoice::Default,
                accent_fill: tokens::color::accent::FILL.rgb(dark),
                accent_on_fill: tokens::color::accent::ON_FILL.rgb(dark),
                accent_text: tokens::color::accent::TEXT.rgb(dark),
                theme_default_accent: tokens::color::accent::FILL.rgb(dark),
                bg_window: tokens::color::bg::WINDOW.rgb(dark),
                bg_sidebar: tokens::color::bg::SIDEBAR.rgb(dark),
                bg_card: tokens::color::bg::CARD.rgb(dark),
                bg_elevated: tokens::color::bg::ELEVATED.rgb(dark),
                fill_hover: tokens::color::fill::HOVER.rgb(dark),
                fill_selected: tokens::color::fill::SELECTED.rgb(dark),
                fill_selected_elevated: tokens::color::fill::SELECTED_ELEVATED.rgb(dark),
                fill_control: tokens::color::fill::CONTROL.rgb(dark),
                fill_control_pressed: tokens::color::fill::CONTROL_PRESSED.rgb(dark),
                fill_keycap: tokens::color::fill::KEYCAP.rgb(dark),
                stroke_divider: tokens::color::stroke::DIVIDER.rgb(dark),
                stroke_control: tokens::color::stroke::CONTROL.rgb(dark),
                stroke_overlay: tokens::color::stroke::OVERLAY.rgb(dark),
                text_primary: tokens::color::text::PRIMARY.rgb(dark),
                text_secondary: tokens::color::text::SECONDARY.rgb(dark),
                text_tertiary: tokens::color::text::TERTIARY.rgb(dark),
                text_on_selection: tokens::color::text::ON_SELECTION.rgb(dark),
                text_on_selection_secondary: tokens::color::text::ON_SELECTION_SECONDARY.rgb(dark),
                text_on_control_secondary: tokens::color::text::ON_CONTROL_SECONDARY.rgb(dark),
                status_danger: tokens::color::status::DANGER.rgb(dark),
                status_success: tokens::color::status::SUCCESS.rgb(dark),
                status_warning: tokens::color::status::WARNING.rgb(dark),
                shadow: tokens::color::chrome::SHADOW.rgb(true),
                highlight: tokens::color::chrome::HIGHLIGHT.rgb(true),
                sheen: tokens::color::chrome::SHEEN.rgb(true),
            },
        };
        p.accent = accent;
        if !matches!(accent, AccentChoice::Default) {
            let (fill, on_fill, text) = match accent {
                AccentChoice::Blue => (
                    tokens::color::accent_palette::blue::FILL.rgb(dark),
                    tokens::color::accent_palette::blue::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::blue::TEXT.rgb(dark),
                ),
                AccentChoice::Purple => (
                    tokens::color::accent_palette::purple::FILL.rgb(dark),
                    tokens::color::accent_palette::purple::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::purple::TEXT.rgb(dark),
                ),
                AccentChoice::Pink => (
                    tokens::color::accent_palette::pink::FILL.rgb(dark),
                    tokens::color::accent_palette::pink::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::pink::TEXT.rgb(dark),
                ),
                AccentChoice::Red => (
                    tokens::color::accent_palette::red::FILL.rgb(dark),
                    tokens::color::accent_palette::red::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::red::TEXT.rgb(dark),
                ),
                AccentChoice::Orange => (
                    tokens::color::accent_palette::orange::FILL.rgb(dark),
                    tokens::color::accent_palette::orange::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::orange::TEXT.rgb(dark),
                ),
                AccentChoice::Yellow => (
                    tokens::color::accent_palette::yellow::FILL.rgb(dark),
                    tokens::color::accent_palette::yellow::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::yellow::TEXT.rgb(dark),
                ),
                AccentChoice::Green => (
                    tokens::color::accent_palette::green::FILL.rgb(dark),
                    tokens::color::accent_palette::green::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::green::TEXT.rgb(dark),
                ),
                AccentChoice::Graphite => (
                    tokens::color::accent_palette::graphite::FILL.rgb(dark),
                    tokens::color::accent_palette::graphite::ON_FILL.rgb(dark),
                    tokens::color::accent_palette::graphite::TEXT.rgb(dark),
                ),
                AccentChoice::Default => unreachable!(),
            };
            p.accent_fill = fill;
            p.accent_on_fill = on_fill;
            p.accent_text = text;
        }
        p
    }

    /// Applies a resolved Theme Studio `.flashtheme` override on top of a base palette.
    pub fn with_studio(&self, studio: &StudioPalette) -> Self {
        let mut p = *self;
        p.dark = studio.is_dark;
        let get = |key: &str, fallback: u32| studio.roles_rgb.get(key).copied().unwrap_or(fallback);
        p.accent_fill = get("accent_fill", p.accent_fill);
        p.accent_on_fill = get("accent_on_fill", p.accent_on_fill);
        p.accent_text = get("accent_text", p.accent_text);
        p.bg_window = get("bg_window", p.bg_window);
        p.bg_sidebar = get("bg_sidebar", p.bg_sidebar);
        p.bg_card = get("bg_card", p.bg_card);
        p.bg_elevated = get("bg_elevated", p.bg_elevated);
        p.fill_hover = get("fill_hover", p.fill_hover);
        p.fill_selected = get("fill_selected", p.fill_selected);
        p.fill_selected_elevated = get("fill_selected_elevated", p.fill_selected_elevated);
        p.fill_control = get("fill_control", p.fill_control);
        p.fill_control_pressed = get("fill_control_pressed", p.fill_control_pressed);
        p.fill_keycap = get("fill_keycap", p.fill_keycap);
        p.stroke_divider = get("stroke_divider", p.stroke_divider);
        p.stroke_control = get("stroke_control", p.stroke_control);
        p.stroke_overlay = get("stroke_overlay", p.stroke_overlay);
        p.text_primary = get("text_primary", p.text_primary);
        p.text_secondary = get("text_secondary", p.text_secondary);
        p.text_tertiary = get("text_tertiary", p.text_tertiary);
        p.text_on_selection = get("text_on_selection", p.text_on_selection);
        p.text_on_selection_secondary =
            get("text_on_selection_secondary", p.text_on_selection_secondary);
        p.text_on_control_secondary = get("text_on_control_secondary", p.text_on_control_secondary);
        p.status_danger = get("status_danger", p.status_danger);
        p.status_success = get("status_success", p.status_success);
        p.status_warning = get("status_warning", p.status_warning);
        p
    }
}

/// Custom `.flashtheme` palette resolved by `flash-core`.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioPalette {
    pub id: String,
    pub is_dark: bool,
    pub glass_opacity: f64,
    pub glass_tint_alpha: f64,
    pub blur_style: String,
    pub roles_rgb: BTreeMap<String, u32>,
}

impl StudioPalette {
    pub fn from_json(val: &serde_json::Value) -> Option<Self> {
        let obj = val.as_object()?;
        let id = obj.get("id")?.as_str()?.to_owned();
        let is_dark = obj.get("is_dark").and_then(|v| v.as_bool()).unwrap_or(true);
        let glass_opacity = obj
            .get("glass_opacity")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.78)
            .clamp(0.20, 0.95);
        let glass_tint_alpha = obj
            .get("glass_tint_alpha")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.12)
            .clamp(0.0, 0.40);
        let blur_style = obj
            .get("blur_style")
            .and_then(|v| v.as_str())
            .unwrap_or("regular")
            .to_owned();
        let mut roles_rgb = BTreeMap::new();
        if let Some(map) = obj.get("roles_rgb").and_then(|v| v.as_object()) {
            for (k, v) in map {
                if let Some(n) = v.as_u64() {
                    roles_rgb.insert(k.clone(), (n & 0xFF_FFFF) as u32);
                }
            }
        }
        if roles_rgb.is_empty() {
            return None;
        }
        Some(Self {
            id,
            is_dark,
            glass_opacity,
            glass_tint_alpha,
            blur_style,
            roles_rgb,
        })
    }
}

/// Optional glass parameters from an active/previewed `.flashtheme`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudioGlass {
    pub opacity: f64,
    pub tint_alpha: f64,
    pub clear: bool,
}
