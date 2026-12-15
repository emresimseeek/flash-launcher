//! The numbers behind Flash's glass, without the OS: how strongly the tint covers the blurred
//! backdrop, the readability curve that keeps bright wallpapers from washing the glass out, and the
//! light and shadow constants. `engine.rs` turns a [`Recipe`] into a composition effect graph.

use serde::Deserialize;

use crate::theme;

/// How a glass surface is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceMode {
    /// Live frosted glass: the blurred desktop behind the surface under a theme tint.
    #[default]
    Glass,
    /// An opaque theme colour (also what glass becomes when Windows turns transparency off).
    Solid,
    /// Pure black for OLED screens, with no glow.
    TrueBlack,
}

/// What the user and Windows ask of the glass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The surface mode the user chose.
    pub mode: SurfaceMode,
    /// Whether the dark theme is in effect.
    pub dark: bool,
    /// Whether Windows' transparency effects are on.
    pub transparency: bool,
    /// How much tint covers the backdrop, 0..1 (glass only).
    pub opacity: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            mode: SurfaceMode::Glass,
            dark: true,
            transparency: true,
            opacity: DEFAULT_OPACITY,
        }
    }
}

/// The default glass opacity.
pub const DEFAULT_OPACITY: f32 = 0.5;

/// Gaussian blur standard deviation in DIPs for the frosted look.
pub const BLUR_SIGMA: f32 = 9.0;

/// Saturation after the blur: a light blur keeps the backdrop's shapes, and a lift over neutral
/// keeps its colour clear instead of a grey haze.
pub const SATURATION: f32 = 1.32;

/// The default strength of the readability curve.
pub const READABILITY: f32 = 0.5;

/// How bright the cursor glint on the rim may get, 0..1 (its opacity at full strength): low, like
/// brushed obsidian catching the light.
pub const EDGE_GLOW: f32 = 0.4;

/// The resolved fill of a surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// Live glass.
    Glass(Recipe),
    /// One opaque colour (sRGB, alpha 255).
    Solid([u8; 3]),
}

/// Everything the effect graph needs for live glass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recipe {
    /// Blur standard deviation in pixels (already scaled for DPI).
    pub blur_sigma: f32,
    /// Saturation after the blur.
    pub saturation: f32,
    /// Arithmetic-composite coefficients of the readability curve (see [`readability`]).
    pub curve: [f32; 4],
    /// The tint colour (sRGB).
    pub tint: [u8; 3],
    /// How much of the tint covers the curved backdrop, 0..1.
    pub tint_weight: f32,
    /// How bright the cursor glint gets, 0..1 (0: no glint is built).
    pub edge_glow: f32,
    /// Whether the readability curve runs as the true quadratic on a second blurred copy of the
    /// backdrop (`false`: its straight chord folded into one colour matrix, one blur pass).
    pub exact_curve: bool,
}

/// The tint under a dark theme: obsidian.
pub const DARK_TINT: [u8; 3] = theme::OBSIDIAN;
/// The tint under a light theme: warm paper.
pub const LIGHT_TINT: [u8; 3] = theme::PAPER;
/// The solid fill under a dark theme.
pub const DARK_SOLID: [u8; 3] = theme::CARD;
/// The solid fill under a light theme.
pub const LIGHT_SOLID: [u8; 3] = theme::PAPER_CARD;

/// Resolves what the surface shows for `style` at `scale` (DPI / 96).
#[must_use]
pub fn resolve(style: Style, scale: f32) -> Fill {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    match style.mode {
        SurfaceMode::TrueBlack => Fill::Solid(theme::SHADOW),
        SurfaceMode::Solid => Fill::Solid(solid(style.dark)),
        // Without Windows' transparency the host backdrop renders flat, so the glass is honest
        // about it and becomes the theme's solid fill.
        SurfaceMode::Glass if !style.transparency => Fill::Solid(solid(style.dark)),
        SurfaceMode::Glass => Fill::Glass(Recipe {
            blur_sigma: BLUR_SIGMA * scale,
            saturation: SATURATION,
            curve: readability(READABILITY, style.dark),
            tint: if style.dark { DARK_TINT } else { LIGHT_TINT },
            tint_weight: tint_weight(style.opacity, style.dark),
            edge_glow: EDGE_GLOW,
            exact_curve: false,
        }),
    }
}

/// The dock's dark glass tint: cool slate, so the blurred desktop reads through a blue-grey cast
/// instead of a neutral smoke.
pub const DOCK_DARK_TINT: [u8; 3] = [18, 22, 30];
/// The dock's light glass tint: a clean, faintly cool frost.
pub const DOCK_LIGHT_TINT: [u8; 3] = [246, 248, 252];
/// The dock's blur in pixels, the same at every DPI: a light frost that keeps the wallpaper's
/// shapes and colours legible behind the icons.
pub const DOCK_BLUR_SIGMA: f32 = 9.0;
/// How bright the cursor light on the dock's rim gets at full strength.
pub const DOCK_EDGE_GLOW: f32 = 0.88;

/// The dock's material level for a glass tint setting: the setting's default of 0.5 is level 0.9.
const DOCK_LEVEL_PER_SETTING: f32 = 1.8;

/// How much tint covers the dock's backdrop for the tint setting `setting` (0..1).
///
/// The setting becomes a material level, then an alpha (dark 0.135, light 0.20 per level, never
/// over 0.65). A low level stays airy; past it the weight blends into a rich cover that rises with
/// the alpha. At the default the dark glass is 0.429 slate over 0.571 of the backdrop and the light
/// glass 0.555 frost.
#[must_use]
pub fn dock_tint_weight(setting: f32, dark: bool) -> f32 {
    let setting = if setting.is_finite() {
        setting.clamp(0.0, 1.0)
    } else {
        DEFAULT_OPACITY
    };
    let per_level = if dark { 0.135 } else { 0.20 };
    let alpha = (setting * DOCK_LEVEL_PER_SETTING * per_level).clamp(0.0, 0.65);
    let level = alpha / per_level;
    let airy = level.min(0.24) + if dark { 0.0 } else { 0.08 };
    let rich = if dark {
        (0.32 + 0.90 * alpha).clamp(0.28, 0.72)
    } else {
        (0.42 + 0.75 * alpha).clamp(0.40, 0.78)
    };
    let t = smoothstep(0.24, 0.65, level);
    airy + (rich - airy) * t
}

/// The dock's version of `fill` for the tint setting `setting`: cool slate (or light frost) glass
/// with an unscaled light blur, the true quadratic readability curve and a bright cursor light.
/// Solid fills are left as they are.
#[must_use]
pub fn dock(fill: Fill, dark: bool, setting: f32) -> Fill {
    match fill {
        Fill::Glass(r) => Fill::Glass(Recipe {
            blur_sigma: DOCK_BLUR_SIGMA,
            curve: readability(READABILITY, dark),
            tint: if dark {
                DOCK_DARK_TINT
            } else {
                DOCK_LIGHT_TINT
            },
            tint_weight: dock_tint_weight(setting, dark),
            edge_glow: DOCK_EDGE_GLOW,
            exact_curve: true,
            ..r
        }),
        solid @ Fill::Solid(_) => solid,
    }
}

/// The brightness of `recipe`'s glass over a grey backdrop of value `x` under a tint of
/// brightness `tint`, as the GPU composes it (saturation leaves grey unchanged).
#[must_use]
pub fn body_at(recipe: &Recipe, x: f32, tint: f32) -> f32 {
    let curved = if recipe.exact_curve {
        curve_at(recipe.curve, x)
    } else {
        let low = curve_at(recipe.curve, 0.0);
        low + (curve_at(recipe.curve, 1.0) - low) * x
    };
    let w = recipe.tint_weight.clamp(0.0, 1.0);
    curved.clamp(0.0, 1.0) * (1.0 - w) + tint * w
}

fn solid(dark: bool) -> [u8; 3] {
    if dark { DARK_SOLID } else { LIGHT_SOLID }
}

/// The readability curve as `ArithmeticComposite` coefficients `[c1, c2, c3, c4]` over the same
/// blurred image fed to both inputs, so the result is `c1 x^2 + (c2 + c3) x + c4` per channel.
///
/// Dark glass pulls highlights down (`x - k x^2`): a white wallpaper ends at `1 - k`, black stays
/// black. Light glass lifts shadows (`x + k (1 - x)^2`): black ends at `k`, white stays white.
/// `k` is clamped to 0..1, where both curves stay monotonic inside 0..1.
#[must_use]
pub fn readability(strength: f32, dark: bool) -> [f32; 4] {
    let k = if strength.is_finite() {
        strength.clamp(0.0, 1.0) * 0.5
    } else {
        0.0
    };
    if dark {
        [-k, 1.0, 0.0, 0.0]
    } else {
        let mid = (1.0 - 2.0 * k) / 2.0;
        [k, mid, mid, k]
    }
}

/// Evaluates [`readability`] coefficients at `x` (what the GPU does per channel).
#[must_use]
pub fn curve_at(c: [f32; 4], x: f32) -> f32 {
    c[0] * x * x + (c[1] + c[2]) * x + c[3]
}

/// The one colour matrix after the blur: a saturation change by `saturation` around Rec. 709
/// luminance (any value, where the stand-alone saturation effect only takes 0..1), then the
/// straight line through `c`'s end points (`curve_at(c, 0)` and `curve_at(c, 1)`), and an opaque
/// result. Row-major 5x4: rows are the input channels and the offset, columns the outputs.
#[must_use]
pub fn body_matrix(c: [f32; 4], saturation: f32) -> [f32; 20] {
    const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
    let offset = curve_at(c, 0.0);
    let gain = curve_at(c, 1.0) - offset;
    let mut m = [0.0; 20];
    for (input, weight) in LUMA.iter().enumerate() {
        for output in 0..3 {
            let own = if input == output { saturation } else { 0.0 };
            m[input * 4 + output] = gain * ((1.0 - saturation) * weight + own);
        }
    }
    m[16] = offset;
    m[17] = offset;
    m[18] = offset;
    m[19] = 1.0;
    m
}

/// How much tint covers the backdrop for a user opacity in 0..1.
///
/// Low opacities stay airy (the backdrop shows more); high ones turn rich enough for text to read
/// over any wallpaper. A smoothstep joins the two so the slider never jumps. Dark glass starts
/// heavier: it is smoked obsidian, so a loud wallpaper reads as a dim, blurred hint behind it
/// rather than a coloured wash.
#[must_use]
pub fn tint_weight(opacity: f32, dark: bool) -> f32 {
    let n = if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        DEFAULT_OPACITY
    };
    let airy = n.min(0.24) + if dark { 0.50 } else { 0.08 };
    let rich = if dark {
        (0.70 + 0.20 * n).clamp(0.70, 0.90)
    } else {
        (0.40 + 0.52 * n).clamp(0.40, 0.90)
    };
    let t = smoothstep(0.24, 0.65, n);
    airy + (rich - airy) * t
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One of the two soft shadows under a surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// ARGB colour.
    pub argb: [u8; 4],
    /// Blur radius in DIPs.
    pub blur: f32,
    /// Downward offset in DIPs.
    pub offset_y: f32,
}

/// The wide, soft lift that floats the surface off the desktop.
pub const LIFT_SHADOW: Shadow = Shadow {
    argb: [70, 0, 4, 12],
    blur: 26.0,
    offset_y: 9.0,
};

/// The tight contact shadow that grounds its edge.
pub const CONTACT_SHADOW: Shadow = Shadow {
    argb: [44, 0, 2, 8],
    blur: 5.0,
    offset_y: 1.5,
};

/// The dock's wide lift: a deep, cool shadow that floats the pill over a bright wallpaper.
pub const DOCK_LIFT_SHADOW: Shadow = Shadow {
    argb: [72, 0, 4, 12],
    blur: 28.0,
    offset_y: 10.0,
};

/// The dock's contact shadow, tight under its edge so it stays crisp over a black window too.
pub const DOCK_CONTACT_SHADOW: Shadow = Shadow {
    argb: [42, 0, 2, 8],
    blur: 6.0,
    offset_y: 2.0,
};

/// How far outside a surface its shadows can reach, in DIPs: the window keeps this much room.
#[must_use]
pub fn shadow_reach() -> f32 {
    (LIFT_SHADOW.blur + LIFT_SHADOW.offset_y).max(DOCK_LIFT_SHADOW.blur + DOCK_LIFT_SHADOW.offset_y)
}

/// The rim glint stroke width in pixels at `scale`: never under 1.25 px so it survives 100 % DPI.
#[must_use]
pub fn rim_width(scale: f32) -> f32 {
    (1.35 * scale).max(1.25)
}

/// The rounded-rectangle radius for a surface of `w` x `h`: never more than half a side.
#[must_use]
pub fn clamp_radius(radius: f32, w: f32, h: f32) -> f32 {
    radius.round().clamp(0.0, (w / 2.0).min(h / 2.0).max(0.0))
}

#[cfg(test)]
#[path = "math_tests.rs"]
mod tests;
