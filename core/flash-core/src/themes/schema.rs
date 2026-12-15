//! `.flashtheme` v1 JSON schema, validation, and deterministic 31-role palette derivation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;

use super::contrast::{ContrastReport, evaluate_contrast};

/// Format identifier stored in every `.flashtheme` v1 document.
pub const THEME_FORMAT: &str = "flash-theme";
/// Current `.flashtheme` schema version.
pub const THEME_VERSION: u32 = 1;
/// Maximum `.flashtheme` file size in bytes (64 KiB).
pub const MAX_THEME_FILE_BYTES: usize = 64 * 1024;
/// Maximum number of custom `.flashtheme` files stored in `<data_dir>/themes/`.
pub const MAX_CUSTOM_THEMES: usize = 64;
/// Built-in / retired theme slugs refused for custom themes.
pub const RESERVED_THEME_IDS: &[&str] = &[
    "system",
    "default",
    "flash_classic",
    "midnight",
    "sunset",
    "light",
    "nord",
    "warm_paper",
    "high_contrast",
];

/// All 31 semantic color role keys matching macOS `FlashColorRole` and Windows `ColorRole`.
pub const ALL_COLOR_ROLES: &[&str] = &[
    "accent_fill",
    "accent_fill_pressed",
    "accent_on_fill",
    "accent_text",
    "bg_window",
    "bg_sidebar",
    "bg_card",
    "bg_elevated",
    "fill_hover",
    "fill_selected",
    "fill_selected_elevated",
    "fill_field",
    "fill_code",
    "fill_control",
    "fill_keycap",
    "fill_control_pressed",
    "stroke_divider",
    "stroke_control",
    "stroke_overlay",
    "stroke_focus",
    "text_primary",
    "text_secondary",
    "text_tertiary",
    "text_on_selection",
    "text_on_selection_secondary",
    "text_on_control",
    "text_on_control_secondary",
    "text_disabled",
    "status_danger",
    "status_success",
    "status_warning",
];

const MAX_NAME_BYTES: usize = 64;
const MAX_AUTHOR_BYTES: usize = 64;
const MAX_ID_BYTES: usize = 48;

/// Glass surface parameters inside a `.flashtheme` v1 document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeGlass {
    /// Background surface opacity (`0.20..=0.95`).
    #[serde(default = "default_glass_opacity")]
    pub opacity: f32,
    /// Optional tint overlay alpha (`0.0..=0.40`).
    #[serde(default = "default_glass_tint_alpha")]
    pub tint_alpha: f32,
    /// Blur style: `"regular"` or `"clear"`.
    #[serde(default = "default_blur_style")]
    pub blur_style: String,
}

const fn default_glass_opacity() -> f32 {
    0.78
}

const fn default_glass_tint_alpha() -> f32 {
    0.12
}

fn default_blur_style() -> String {
    "regular".to_owned()
}

impl Default for ThemeGlass {
    fn default() -> Self {
        Self {
            opacity: default_glass_opacity(),
            tint_alpha: default_glass_tint_alpha(),
            blur_style: default_blur_style(),
        }
    }
}

/// Core swatches and optional role overrides inside a `.flashtheme` v1 document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemePaletteInput {
    /// Primary window surface (`#RRGGBB`).
    pub surface: String,
    /// Elevated surface for popovers/cards (`#RRGGBB`).
    pub surface_elevated: String,
    /// Divider / border color (`#RRGGBB`).
    pub border: String,
    /// Primary text color (`#RRGGBB`).
    pub text_primary: String,
    /// Secondary text color (`#RRGGBB`).
    pub text_secondary: String,
    /// Primary accent fill color (`#RRGGBB`).
    pub accent: String,
    /// Optional danger status color (`#RRGGBB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_danger: Option<String>,
    /// Optional success status color (`#RRGGBB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_success: Option<String>,
    /// Optional warning status color (`#RRGGBB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_warning: Option<String>,
    /// Optional explicit overrides for any of the 31 semantic color roles (`role -> "#RRGGBB"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, String>,
}

/// Canonical `.flashtheme` v1 JSON document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeDocument {
    /// Always `"flash-theme"`.
    #[serde(default = "default_format")]
    pub format: String,
    /// Schema version (`1`).
    #[serde(default = "default_version")]
    pub version: u32,
    /// Lowercase theme slug (`[a-z0-9][a-z0-9_-]{0,47}`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Theme author (optional).
    #[serde(default)]
    pub author: String,
    /// Fixed polarity: `"dark"` or `"light"`.
    pub appearance: String,
    /// Glass appearance settings.
    #[serde(default)]
    pub glass: ThemeGlass,
    /// Core swatches and optional per-role overrides.
    pub palette: ThemePaletteInput,
}

fn default_format() -> String {
    THEME_FORMAT.to_owned()
}

const fn default_version() -> u32 {
    THEME_VERSION
}

/// Complete resolved 31-role palette consumed directly by macOS `CustomThemeStore` and Windows
/// `CustomThemePalette`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedPalette {
    /// Theme slug.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Author name.
    pub author: String,
    /// `"dark"` or `"light"`.
    pub appearance: String,
    /// Convenience polarity boolean (`appearance == "dark"`).
    pub is_dark: bool,
    /// Clamped glass surface opacity (`0.20..=0.95`).
    pub glass_opacity: f32,
    /// Clamped glass tint alpha (`0.0..=0.40`).
    pub glass_tint_alpha: f32,
    /// `"regular"` or `"clear"`.
    pub blur_style: String,
    /// All 31 semantic color roles formatted as `"#RRGGBB"`.
    pub roles: BTreeMap<String, String>,
    /// All 31 semantic color roles as `0xRRGGBB` integers.
    pub roles_rgb: BTreeMap<String, u32>,
}

/// Lightweight list entry returned in `flash_studio_state_json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeSummary {
    /// Theme slug.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Author name.
    pub author: String,
    /// `"dark"` or `"light"`.
    pub appearance: String,
    /// True if all mandatory WCAG 2.1 AA contrast pairs pass.
    pub passes_aa: bool,
    /// Resolved 31-role palette for instant picker preview and activation.
    pub resolved: ResolvedPalette,
    /// Original editable `.flashtheme` document.
    pub document: ThemeDocument,
}

/// Preview response returned by `theme_preview` / `theme_preview_contrast`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemePreview {
    /// Complete derived 31-role palette.
    pub resolved: ResolvedPalette,
    /// WCAG 2.1 AA contrast report.
    pub contrast: ContrastReport,
}

impl ThemeDocument {
    /// Validates every field of this `.flashtheme` v1 document and returns a normalized copy.
    pub fn validate_and_normalize(&self) -> Result<Self, Error> {
        if self.format != THEME_FORMAT {
            return Err(Error::InvalidArgument {
                what: "theme format must be \"flash-theme\"",
            });
        }
        if self.version != THEME_VERSION {
            return Err(Error::InvalidArgument {
                what: "unsupported theme version (expected 1)",
            });
        }
        validate_theme_id(&self.id)?;
        let name = self.name.trim();
        if name.is_empty() || name.len() > MAX_NAME_BYTES || name.chars().any(char::is_control) {
            return Err(Error::InvalidArgument {
                what: "theme name must be 1..=64 single-line bytes",
            });
        }
        let author = self.author.trim();
        if author.len() > MAX_AUTHOR_BYTES || author.chars().any(char::is_control) {
            return Err(Error::InvalidArgument {
                what: "theme author must be <= 64 single-line bytes",
            });
        }
        if self.appearance != "dark" && self.appearance != "light" {
            return Err(Error::InvalidArgument {
                what: "theme appearance must be \"dark\" or \"light\"",
            });
        }
        if !self.glass.opacity.is_finite() || !(0.20..=0.95).contains(&self.glass.opacity) {
            return Err(Error::InvalidArgument {
                what: "theme glass.opacity must be between 0.20 and 0.95",
            });
        }
        if !self.glass.tint_alpha.is_finite() || !(0.0..=0.40).contains(&self.glass.tint_alpha) {
            return Err(Error::InvalidArgument {
                what: "theme glass.tint_alpha must be between 0.0 and 0.40",
            });
        }
        if self.glass.blur_style != "regular" && self.glass.blur_style != "clear" {
            return Err(Error::InvalidArgument {
                what: "theme glass.blur_style must be \"regular\" or \"clear\"",
            });
        }
        let surface = normalize_hex(&self.palette.surface, "palette.surface")?;
        let surface_elevated =
            normalize_hex(&self.palette.surface_elevated, "palette.surface_elevated")?;
        let border = normalize_hex(&self.palette.border, "palette.border")?;
        let text_primary = normalize_hex(&self.palette.text_primary, "palette.text_primary")?;
        let text_secondary = normalize_hex(&self.palette.text_secondary, "palette.text_secondary")?;
        let accent = normalize_hex(&self.palette.accent, "palette.accent")?;
        let status_danger = self
            .palette
            .status_danger
            .as_deref()
            .map(|h| normalize_hex(h, "palette.status_danger"))
            .transpose()?;
        let status_success = self
            .palette
            .status_success
            .as_deref()
            .map(|h| normalize_hex(h, "palette.status_success"))
            .transpose()?;
        let status_warning = self
            .palette
            .status_warning
            .as_deref()
            .map(|h| normalize_hex(h, "palette.status_warning"))
            .transpose()?;
        let mut overrides = BTreeMap::new();
        for (role, hex) in &self.palette.overrides {
            if !ALL_COLOR_ROLES.contains(&role.as_str()) {
                return Err(Error::InvalidArgument {
                    what: "unknown semantic color role in palette.overrides",
                });
            }
            overrides.insert(role.clone(), normalize_hex(hex, "palette.overrides")?);
        }
        Ok(Self {
            format: THEME_FORMAT.to_owned(),
            version: THEME_VERSION,
            id: self.id.clone(),
            name: name.to_owned(),
            author: author.to_owned(),
            appearance: self.appearance.clone(),
            glass: self.glass.clone(),
            palette: ThemePaletteInput {
                surface,
                surface_elevated,
                border,
                text_primary,
                text_secondary,
                accent,
                status_danger,
                status_success,
                status_warning,
                overrides,
            },
        })
    }

    /// Deterministically derives all 31 semantic UI roles into a [`ResolvedPalette`].
    #[expect(
        clippy::too_many_lines,
        reason = "single table deriving all 31 semantic UI color roles deterministically"
    )]
    pub fn resolve(&self) -> Result<ResolvedPalette, Error> {
        let doc = self.validate_and_normalize()?;
        let is_dark = doc.appearance == "dark";
        let surface = parse_hex_rgb(&doc.palette.surface)?;
        let elevated = parse_hex_rgb(&doc.palette.surface_elevated)?;
        let border = parse_hex_rgb(&doc.palette.border)?;
        let text_primary = parse_hex_rgb(&doc.palette.text_primary)?;
        let text_secondary = parse_hex_rgb(&doc.palette.text_secondary)?;
        let accent = parse_hex_rgb(&doc.palette.accent)?;
        let status_danger = match &doc.palette.status_danger {
            Some(h) => parse_hex_rgb(h)?,
            None => {
                if is_dark {
                    0xFF_5C5C
                } else {
                    0xC9_2A2A
                }
            }
        };
        let status_success = match &doc.palette.status_success {
            Some(h) => parse_hex_rgb(h)?,
            None => {
                if is_dark {
                    u32::from_be_bytes([0, 0x4c, 0xd9, 0x64])
                } else {
                    u32::from_be_bytes([0, 0x1e, 0x7e, 0x34])
                }
            }
        };
        let status_warning = match &doc.palette.status_warning {
            Some(h) => parse_hex_rgb(h)?,
            None => {
                if is_dark {
                    0xFF_C145
                } else {
                    0xB2_6A00
                }
            }
        };

        let mix_target = if is_dark { 0xFF_FFFF } else { 0x00_0000 };
        let accent_pressed = blend_rgb(accent, if is_dark { 0x00_0000 } else { 0xFF_FFFF }, 0.16);
        let accent_on_fill = pick_high_contrast_fg(accent);
        let accent_text = ensure_text_contrast(accent, surface, is_dark);

        let bg_sidebar = blend_rgb(surface, elevated, 0.35);
        let bg_card = blend_rgb(surface, elevated, 0.55);
        let fill_hover = blend_rgb(surface, mix_target, if is_dark { 0.08 } else { 0.05 });
        let fill_selected = blend_rgb(surface, accent, if is_dark { 0.24 } else { 0.16 });
        let fill_selected_elevated = blend_rgb(elevated, accent, if is_dark { 0.28 } else { 0.20 });
        let fill_field = blend_rgb(
            surface,
            if is_dark { 0x00_0000 } else { 0xFF_FFFF },
            if is_dark { 0.22 } else { 0.45 },
        );
        let fill_code = blend_rgb(surface, elevated, 0.72);
        let fill_control = blend_rgb(surface, mix_target, if is_dark { 0.12 } else { 0.07 });
        let fill_control_pressed =
            blend_rgb(surface, mix_target, if is_dark { 0.19 } else { 0.13 });
        let fill_keycap = blend_rgb(elevated, mix_target, if is_dark { 0.10 } else { 0.04 });

        let stroke_divider = blend_rgb(surface, border, 0.65);
        let stroke_overlay = blend_rgb(elevated, border, 0.85);
        let text_tertiary = blend_rgb(text_secondary, surface, 0.32);
        let text_disabled = blend_rgb(text_secondary, surface, 0.55);
        let text_on_selection = pick_readable_on(fill_selected, text_primary, is_dark);
        let text_on_selection_secondary = blend_rgb(text_on_selection, fill_selected, 0.25);
        let text_on_control = pick_readable_on(fill_control, text_primary, is_dark);
        let text_on_control_secondary = blend_rgb(text_on_control, fill_control, 0.28);

        let mut roles_rgb = BTreeMap::new();
        let derived: [(&str, u32); 31] = [
            ("accent_fill", accent),
            ("accent_fill_pressed", accent_pressed),
            ("accent_on_fill", accent_on_fill),
            ("accent_text", accent_text),
            ("bg_window", surface),
            ("bg_sidebar", bg_sidebar),
            ("bg_card", bg_card),
            ("bg_elevated", elevated),
            ("fill_hover", fill_hover),
            ("fill_selected", fill_selected),
            ("fill_selected_elevated", fill_selected_elevated),
            ("fill_field", fill_field),
            ("fill_code", fill_code),
            ("fill_control", fill_control),
            ("fill_keycap", fill_keycap),
            ("fill_control_pressed", fill_control_pressed),
            ("stroke_divider", stroke_divider),
            ("stroke_control", border),
            ("stroke_overlay", stroke_overlay),
            ("stroke_focus", accent),
            ("text_primary", text_primary),
            ("text_secondary", text_secondary),
            ("text_tertiary", text_tertiary),
            ("text_on_selection", text_on_selection),
            ("text_on_selection_secondary", text_on_selection_secondary),
            ("text_on_control", text_on_control),
            ("text_on_control_secondary", text_on_control_secondary),
            ("text_disabled", text_disabled),
            ("status_danger", status_danger),
            ("status_success", status_success),
            ("status_warning", status_warning),
        ];
        for (role, rgb) in derived {
            roles_rgb.insert(role.to_owned(), rgb);
        }
        for (role, hex) in &doc.palette.overrides {
            let rgb = parse_hex_rgb(hex)?;
            roles_rgb.insert(role.clone(), rgb);
        }
        let roles = roles_rgb
            .iter()
            .map(|(k, &v)| (k.clone(), rgb_to_hex(v)))
            .collect();

        Ok(ResolvedPalette {
            id: doc.id,
            name: doc.name,
            author: doc.author,
            appearance: doc.appearance,
            is_dark,
            glass_opacity: doc.glass.opacity,
            glass_tint_alpha: doc.glass.tint_alpha,
            blur_style: doc.glass.blur_style,
            roles,
            roles_rgb,
        })
    }

    /// Resolves this theme and evaluates its WCAG 2.1 AA contrast report.
    pub fn preview(&self) -> Result<ThemePreview, Error> {
        let resolved = self.resolve()?;
        let contrast = evaluate_contrast(&resolved);
        Ok(ThemePreview { resolved, contrast })
    }
}

/// Validates a custom theme slug (`^[a-z0-9][a-z0-9_-]{0,47}$`) and refuses reserved built-in ids.
pub fn validate_theme_id(id: &str) -> Result<(), Error> {
    if id.is_empty()
        || id.len() > MAX_ID_BYTES
        || !id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(Error::InvalidArgument {
            what: "theme id must match [a-z0-9][a-z0-9_-]{0,47}",
        });
    }
    if RESERVED_THEME_IDS.contains(&id) {
        return Err(Error::InvalidArgument {
            what: "theme id conflicts with a built-in Flash theme",
        });
    }
    Ok(())
}

/// Parses a `#RRGGBB` hex string into a `0xRRGGBB` `u32`.
pub fn parse_hex_rgb(hex: &str) -> Result<u32, Error> {
    let trimmed = hex.trim();
    let digits = trimmed.strip_prefix('#').ok_or(Error::InvalidArgument {
        what: "color must be formatted as #RRGGBB",
    })?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::InvalidArgument {
            what: "color must be formatted as #RRGGBB",
        });
    }
    u32::from_str_radix(digits, 16).map_err(|_| Error::InvalidArgument {
        what: "color must be formatted as #RRGGBB",
    })
}

/// Formats a `0xRRGGBB` `u32` as uppercase `#RRGGBB`.
#[must_use]
pub fn rgb_to_hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0x00FF_FFFF)
}

fn normalize_hex(hex: &str, what: &'static str) -> Result<String, Error> {
    parse_hex_rgb(hex)
        .map(rgb_to_hex)
        .map_err(|_| Error::InvalidArgument { what })
}

fn blend_rgb(start_rgb: u32, end_rgb: u32, factor: f32) -> u32 {
    let clamped = factor.clamp(0.0, 1.0);
    let mix = |ch_start: u8, ch_end: u8| -> u32 {
        let va = f32::from(ch_start);
        let vb = f32::from(ch_end);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0.0..=255.0 before rounding"
        )]
        {
            (va + (vb - va) * clamped).clamp(0.0, 255.0).round() as u32
        }
    };
    let red = mix(
        ((start_rgb >> 16) & 0xFF) as u8,
        ((end_rgb >> 16) & 0xFF) as u8,
    );
    let green = mix(
        ((start_rgb >> 8) & 0xFF) as u8,
        ((end_rgb >> 8) & 0xFF) as u8,
    );
    let blue = mix((start_rgb & 0xFF) as u8, (end_rgb & 0xFF) as u8);
    (red << 16) | (green << 8) | blue
}

fn pick_high_contrast_fg(bg: u32) -> u32 {
    let white = super::contrast::contrast_ratio(0xFF_FFFF, bg);
    let near_black = super::contrast::contrast_ratio(0x0D_0F14, bg);
    if white >= near_black {
        0xFF_FFFF
    } else {
        0x0D_0F14
    }
}

fn pick_readable_on(bg: u32, preferred: u32, is_dark: bool) -> u32 {
    if super::contrast::contrast_ratio(preferred, bg) >= 4.5 {
        return preferred;
    }
    let fallback = if is_dark { 0xFF_FFFF } else { 0x0D_0F14 };
    if super::contrast::contrast_ratio(fallback, bg)
        >= super::contrast::contrast_ratio(preferred, bg)
    {
        fallback
    } else {
        preferred
    }
}

fn ensure_text_contrast(accent: u32, surface: u32, is_dark: bool) -> u32 {
    if super::contrast::contrast_ratio(accent, surface) >= 4.5 {
        return accent;
    }
    let target = if is_dark { 0xFF_FFFF } else { 0x0A_0C10 };
    for step in 1_u8..=10 {
        let candidate = blend_rgb(accent, target, f32::from(step) * 0.08);
        if super::contrast::contrast_ratio(candidate, surface) >= 4.5 {
            return candidate;
        }
    }
    blend_rgb(accent, target, 0.72)
}
