//! Flash's Space Black Matte palette for every helper surface: the dock, the island, the top bar,
//! the detail cards, the menus, the previews and the HUD. Every colour the helper draws comes from
//! here, so the surfaces stay one quiet family: smoked obsidian glass, hairline rims, a warm
//! champagne-silver accent and no saturated glow.
//!
//! The dark values are the ones the floating overlays already use
//! (`apps/windows/Flash.Kit/Display/ColorLoupeModel.cs`,
//! `apps/mac/Flash/Sources/FlashKit/Design/FloatingTimerMetrics.swift`). The light values are the
//! warm paper roles of `design/TOKENS.md`. Pure data, tested on every OS.

/// An sRGB colour, alpha applied where it is drawn.
pub type Rgb = [u8; 3];

/// The deepest obsidian, behind everything.
pub const DEEPEST: Rgb = [0x06, 0x06, 0x06];
/// Obsidian window surface (`bg.window`).
pub const OBSIDIAN: Rgb = [0x0B, 0x0B, 0x0B];
/// Raised surfaces such as menus (`bg.elevated`).
pub const ELEVATED: Rgb = [0x1B, 0x1B, 0x1B];
/// The HUD's surface (`hud.bg`).
pub const HUD_BG: Rgb = [0x11, 0x11, 0x13];
/// Cards (`bg.card`).
pub const CARD: Rgb = [0x16, 0x16, 0x16];
/// Control fills and tiles (`fill.control`).
pub const CONTROL: Rgb = [0x20, 0x20, 0x20];
/// Divider lines (`stroke.divider`).
pub const DIVIDER: Rgb = [0x23, 0x23, 0x23];
/// Control rims (`stroke.control`).
pub const STROKE_CONTROL: Rgb = [0x2E, 0x2E, 0x2E];
/// Glass rims of overlays (`stroke.overlay`).
pub const STROKE_OVERLAY: Rgb = [0x36, 0x36, 0x36];
/// The HUD's hairline (`hud.border`).
pub const HUD_BORDER: Rgb = [0x2E, 0x2E, 0x34];
/// Warm champagne-silver accent fill (`accent.fill`).
pub const CHAMPAGNE: Rgb = [0xD6, 0xCF, 0xC2];
/// Accent text (`accent.text`).
pub const CHAMPAGNE_TEXT: Rgb = [0xE5, 0xDE, 0xC9];
/// Warm pearl sheen on glass (`chrome.sheen`).
pub const PEARL: Rgb = [0xEB, 0xE1, 0xCD];
/// The brightest specular glint (`chrome.beamGlint`).
pub const GLINT: Rgb = [0xF5, 0xEF, 0xE4];
/// Primary text (`text.primary`).
pub const TEXT: Rgb = [0xF4, 0xF4, 0xF5];
/// Secondary text (`text.onControlSecondary`).
pub const TEXT_SECONDARY: Rgb = [0xC8, 0xC8, 0xD0];
/// Disabled text (`text.disabled`).
pub const TEXT_DISABLED: Rgb = [0x52, 0x52, 0x5B];
/// Success, and the camera-in-use dot (`status.success`).
pub const SUCCESS: Rgb = [0x34, 0xC7, 0x7B];
/// Caution, and the microphone-in-use dot (`status.warning`).
pub const WARNING: Rgb = [0xF5, 0xB0, 0x41];
/// Danger: low battery, a recording light (`status.danger`).
pub const DANGER: Rgb = [0xFB, 0x71, 0x85];
/// Pure black, only for shadows.
pub const SHADOW: Rgb = [0x00, 0x00, 0x00];

/// Warm paper surface under a light theme.
pub const PAPER: Rgb = [0xFA, 0xF7, 0xF0];
/// Warm paper cards under a light theme.
pub const PAPER_CARD: Rgb = [0xF2, 0xED, 0xE3];
/// Control fills under a light theme.
pub const PAPER_CONTROL: Rgb = [0xE9, 0xE3, 0xD5];
/// Rims under a light theme.
pub const PAPER_STROKE: Rgb = [0xDC, 0xD4, 0xC3];
/// Dividers under a light theme.
pub const PAPER_DIVIDER: Rgb = [0xE0, 0xD9, 0xCA];
/// Ink under a light theme.
pub const INK: Rgb = [0x1C, 0x19, 0x17];
/// Secondary ink under a light theme.
pub const INK_SECONDARY: Rgb = [0x3A, 0x36, 0x31];
/// Disabled ink under a light theme.
pub const INK_DISABLED: Rgb = [0xA8, 0xA0, 0x95];

/// The strongest alpha any glow behind a surface may reach: a sheen, never a coloured halo.
pub const GLOW_MAX: f32 = 0.08;
const _: () = assert!(GLOW_MAX > 0.0 && GLOW_MAX <= 0.08);

/// The colour roles of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Whether this is the dark palette.
    pub dark: bool,
    /// Window and solid-glass surface.
    pub surface: Rgb,
    /// Card and HUD surface.
    pub card: Rgb,
    /// Control fill, tiles and tracks.
    pub control: Rgb,
    /// 1 px control rim.
    pub stroke: Rgb,
    /// 1 px glass rim of overlays.
    pub overlay: Rgb,
    /// Divider lines.
    pub divider: Rgb,
    /// Accent fill: switches on, sliders, progress.
    pub accent: Rgb,
    /// Text and glyphs on an accent fill.
    pub on_accent: Rgb,
    /// Sheen and specular highlights on glass.
    pub sheen: Rgb,
    /// Primary text and glyphs.
    pub text: Rgb,
    /// Secondary text.
    pub text_secondary: Rgb,
    /// Disabled text.
    pub text_disabled: Rgb,
}

/// Space Black Matte.
pub const DARK: Palette = Palette {
    dark: true,
    surface: OBSIDIAN,
    card: HUD_BG,
    control: CONTROL,
    stroke: STROKE_CONTROL,
    overlay: STROKE_OVERLAY,
    divider: DIVIDER,
    accent: CHAMPAGNE,
    on_accent: OBSIDIAN,
    sheen: PEARL,
    text: TEXT,
    text_secondary: TEXT_SECONDARY,
    text_disabled: TEXT_DISABLED,
};

/// Warm paper, for a light system theme.
pub const LIGHT: Palette = Palette {
    dark: false,
    surface: PAPER,
    card: PAPER_CARD,
    control: PAPER_CONTROL,
    stroke: PAPER_STROKE,
    overlay: PAPER_STROKE,
    divider: PAPER_DIVIDER,
    accent: INK_SECONDARY,
    on_accent: PAPER,
    sheen: GLINT,
    text: INK,
    text_secondary: INK_SECONDARY,
    text_disabled: INK_DISABLED,
};

/// The palette for a dark (`true`) or light theme.
#[must_use]
pub const fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

/// The largest difference between two channels of `rgb`: 0 for a neutral grey, 255 for a pure
/// primary. The palette's neutrals stay under a few steps; only the status colours go higher.
#[must_use]
pub fn chroma([r, g, b]: Rgb) -> u8 {
    r.max(g).max(b) - r.min(g).min(b)
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
