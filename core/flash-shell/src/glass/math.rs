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
        }),
    }
}

/// The dock's dark glass tint: a cool graphite a shade above the other surfaces' obsidian.
pub const DOCK_DARK_TINT: [u8; 3] = [0x14, 0x14, 0x18];

/// How much less tint the dock's dark glass carries than the other surfaces.
const DOCK_TINT_EASE: f32 = 0.16;
/// The least tint the dock's dark glass keeps.
const DOCK_TINT_MIN: f32 = 0.5;

/// The dock's version of `fill`: on a dark theme its glass is lighter and cooler, so the capsule
/// reads as glass over a bright wallpaper instead of a black slab, while the island and the bar keep
/// their deeper smoke. Solid fills and light glass are left as they are.
#[must_use]
pub fn dock(fill: Fill, dark: bool) -> Fill {
    match fill {
        Fill::Glass(r) if dark => Fill::Glass(Recipe {
            tint: DOCK_DARK_TINT,
            tint_weight: (r.tint_weight - DOCK_TINT_EASE).max(DOCK_TINT_MIN),
            ..r
        }),
        other => other,
    }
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

/// How far outside a surface its shadows can reach, in DIPs: the window keeps this much room.
#[must_use]
pub fn shadow_reach() -> f32 {
    LIFT_SHADOW.blur + LIFT_SHADOW.offset_y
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
