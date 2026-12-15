//! The light on the dock's glass, all in the composition tree above the glass body so nothing is
//! redrawn when the pill grows or shrinks:
//!
//! - a sheen: white at 5.5 % (dark) or 18 % (light) along the top, gone by a third of the height;
//! - a static 1 px rim whose gradient runs diagonally from the top-left corner, bright at the top,
//!   dim along the long edges and a little brighter again at the far end;
//! - a cursor light: a `PointLight` over a `SceneLightingEffect` (Blinn-Phong), turned into white
//!   whose alpha is the light's brightness and masked to a thin rim stroke, so it glints only on
//!   the edge under the pointer and an unlit rim adds nothing.
//!
//! Gradients use relative mapping and the light's mask is a live visual surface of a white rim
//! stroke, so a resize only sets sizes.

use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Color;
use windows::UI::Composition::Effects::{SceneLightingEffect, SceneLightingEffectReflectanceModel};
use windows::UI::Composition::{
    CompositionLinearGradientBrush, CompositionMappingMode, CompositionRoundedRectangleGeometry,
    CompositionStretch, CompositionVisualSurface, Compositor, ContainerVisual, PointLight,
    ShapeVisual, SpriteVisual,
};
use windows::core::{HSTRING, Interface, Result};
use windows_numerics::{Vector2, Vector3};

use super::effects;
use super::engine::Host;

/// How bright the sheen starts along the top on dark and light glass.
const SHEEN: (f32, f32) = (0.055_f32, 0.18);
/// Where the sheen has faded out, as a share of the height.
const SHEEN_END: f32 = 0.34;
/// The static rim's gradient stops (position, dark alpha, light alpha).
const RIM_STOPS: [(f32, f32, f32); 4] = [
    (0.0_f32, 0.54, 0.88),
    (0.30_f32, 0.18, 0.42),
    (0.65_f32, 0.12, 0.28),
    (1.0_f32, 0.32, 0.64),
];
/// Where the rim gradient ends, as a share of the width (it ends at the full height).
const RIM_DIAGONAL: f32 = 0.45;
/// The cursor light's height above the glass in DIPs.
const LIGHT_HEIGHT: f32 = 58.0;
/// Where the light waits while the pointer is away (window pixels, off every surface).
const PARKED: f32 = -2000.0;
/// The light's attenuation: constant, linear and quadratic, per pixel of distance.
const ATTENUATION: (f32, f32, f32) = (1.0, 0.004, 0.000_045);
/// Lighting amounts at full edge glow: diffuse, specular, and the specular power.
const LIGHTING: (f32, f32, f32) = (0.85_f32, 0.80, 28.0);

/// The width of the static rim in pixels at `scale`.
#[must_use]
pub fn rim_width(scale: f32) -> f32 {
    scale.max(1.0)
}

/// The rim's light layers of one pane.
pub struct Rim {
    parent: ContainerVisual,
    sheen: SpriteVisual,
    sheen_clip: CompositionRoundedRectangleGeometry,
    edge: ShapeVisual,
    edge_shape: CompositionRoundedRectangleGeometry,
    edge_width: f32,
    glint: Option<Glint>,
}

struct Glint {
    sprite: SpriteVisual,
    light: PointLight,
    height: f32,
    mask: ShapeVisual,
    mask_shape: CompositionRoundedRectangleGeometry,
    mask_surface: CompositionVisualSurface,
    mask_width: f32,
}

impl Rim {
    /// Builds the layers on top of `parent`'s children for a pane of corner `radius` px.
    pub fn new(
        host: &Host,
        parent: &ContainerVisual,
        dark: bool,
        scale: f32,
        radius: f32,
        glow: f32,
    ) -> Result<Self> {
        let c = &host.compositor;
        let white = |alpha: f32| Color {
            A: crate::units::byte(alpha.clamp(0.0, 1.0)),
            R: 255,
            G: 255,
            B: 255,
        };
        let edge_scale = (glow / super::math::DOCK_EDGE_GLOW).clamp(0.0, 1.35);
        let sheen = c.CreateSpriteVisual()?;
        let top = if dark { SHEEN.0 } else { SHEEN.1 } * edge_scale;
        let sheen_brush = gradient(
            c,
            (0.0_f32, 0.0),
            (0.0_f32, 1.0),
            &[
                (0.0, white(top)),
                (SHEEN_END, white(0.0)),
                (1.0, white(0.0)),
            ],
        )?;
        sheen.SetBrush(&sheen_brush)?;
        let sheen_clip = c.CreateRoundedRectangleGeometry()?;
        sheen.SetClip(&c.CreateGeometricClipWithGeometry(&sheen_clip)?)?;
        let edge = c.CreateShapeVisual()?;
        let edge_shape = c.CreateRoundedRectangleGeometry()?;
        let stroke = gradient(
            c,
            (0.0_f32, 0.0),
            (RIM_DIAGONAL, 1.0),
            &RIM_STOPS.map(|(at, d, l)| (at, white(if dark { d } else { l } * edge_scale))),
        )?;
        let shape = c.CreateSpriteShapeWithGeometry(&edge_shape)?;
        let edge_width = rim_width(scale);
        shape.SetStrokeBrush(&stroke)?;
        shape.SetStrokeThickness(edge_width)?;
        edge.Shapes()?.Append(&shape)?;
        let children = parent.Children()?;
        children.InsertAtTop(&sheen)?;
        children.InsertAtTop(&edge)?;
        // The cursor light is a nicety: a device or build that refuses the lighting graph keeps the
        // static rim and the pane's own spot glint.
        let glint = if glow > 0.05 {
            Glint::new(host, parent, scale, glow).ok()
        } else {
            None
        };
        let rim = Self {
            parent: parent.clone(),
            sheen,
            sheen_clip,
            edge,
            edge_shape,
            edge_width,
            glint,
        };
        rim.set_corner(radius)?;
        Ok(rim)
    }

    /// Whether the cursor light was built (else the pane keeps its spot glint).
    #[must_use]
    pub fn lit(&self) -> bool {
        self.glint.is_some()
    }

    /// Sizes every layer to a `w` x `h` pane.
    pub fn resize(&self, w: f32, h: f32) -> Result<()> {
        let size = Vector2::new(w, h);
        self.sheen.SetSize(size)?;
        self.sheen_clip.SetSize(size)?;
        self.edge.SetSize(size)?;
        let half = self.edge_width / 2.0;
        self.edge_shape.SetOffset(Vector2::new(half, half))?;
        self.edge_shape.SetSize(Vector2::new(
            (w - self.edge_width).max(0.0),
            (h - self.edge_width).max(0.0),
        ))?;
        if let Some(g) = &self.glint {
            g.sprite.SetSize(size)?;
            g.mask.SetSize(size)?;
            g.mask_surface.SetSourceSize(size)?;
            let half = g.mask_width / 2.0;
            g.mask_shape.SetOffset(Vector2::new(half, half))?;
            g.mask_shape.SetSize(Vector2::new(
                (w - g.mask_width).max(0.0),
                (h - g.mask_width).max(0.0),
            ))?;
        }
        Ok(())
    }

    /// Changes the corner radius of every layer.
    pub fn set_corner(&self, radius: f32) -> Result<()> {
        let r = radius.max(0.0);
        self.sheen_clip.SetCornerRadius(Vector2::new(r, r))?;
        let inner = (r - self.edge_width / 2.0).max(0.0);
        self.edge_shape
            .SetCornerRadius(Vector2::new(inner, inner))?;
        if let Some(g) = &self.glint {
            let inner = (r - g.mask_width / 2.0).max(0.0);
            g.mask_shape.SetCornerRadius(Vector2::new(inner, inner))?;
        }
        Ok(())
    }

    /// Moves the cursor light to `(x, y)` (pane pixels) at `intensity` 0..1; at 0 it is parked.
    pub fn set_light(&self, x: f32, y: f32, intensity: f32) -> Result<()> {
        let Some(g) = &self.glint else {
            return Ok(());
        };
        let i = intensity.clamp(0.0, 1.0);
        if i <= 0.001 {
            g.light.SetOffset(Vector3::new(PARKED, PARKED, g.height))?;
            return g.light.SetIntensity(0.0);
        }
        g.light.SetOffset(Vector3::new(x, y, g.height))?;
        g.light.SetIntensity(i)
    }
}

impl Drop for Rim {
    fn drop(&mut self) {
        if let Ok(children) = self.parent.Children() {
            let _ = children.Remove(&self.sheen);
            let _ = children.Remove(&self.edge);
            if let Some(g) = &self.glint {
                let _ = g.light.Targets().and_then(|t| t.RemoveAll());
                let _ = children.Remove(&g.sprite);
            }
        }
    }
}

impl Glint {
    fn new(host: &Host, parent: &ContainerVisual, scale: f32, glow: f32) -> Result<Self> {
        let c = &host.compositor;
        let lighting = SceneLightingEffect::new()?;
        lighting.SetAmbientAmount(0.0)?;
        lighting.SetDiffuseAmount(LIGHTING.0 * glow)?;
        lighting.SetSpecularAmount(LIGHTING.1 * glow)?;
        lighting.SetSpecularShine(LIGHTING.2)?;
        lighting.SetReflectanceModel(SceneLightingEffectReflectanceModel::BlinnPhong)?;
        let lit: IGraphicsEffectSource = lighting.cast()?;
        let coverage = effects::color_matrix(lit, effects::LIGHT_TO_ALPHA);
        let masked = effects::arithmetic(
            effects::as_source(&coverage)?,
            effects::source("mask")?,
            [1.0, 0.0, 0.0, 0.0],
        );
        let brush = c.CreateEffectFactory(&masked)?.CreateBrush()?;
        // The mask is a white stroke drawn by the compositor itself and read back as a surface the
        // size of the pane: it follows every resize, where a stretched bitmap would not.
        let mask_width = (1.35 * scale).max(1.25);
        let mask = c.CreateShapeVisual()?;
        let mask_shape = c.CreateRoundedRectangleGeometry()?;
        let stroke = c.CreateSpriteShapeWithGeometry(&mask_shape)?;
        stroke.SetStrokeBrush(&c.CreateColorBrushWithColor(Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        })?)?;
        stroke.SetStrokeThickness(mask_width)?;
        mask.Shapes()?.Append(&stroke)?;
        let mask_surface = c.CreateVisualSurface()?;
        mask_surface.SetSourceVisual(&mask)?;
        let mask_brush = c.CreateSurfaceBrushWithSurface(&mask_surface)?;
        mask_brush.SetStretch(CompositionStretch::None)?;
        mask_brush.SetHorizontalAlignmentRatio(0.0)?;
        mask_brush.SetVerticalAlignmentRatio(0.0)?;
        brush.SetSourceParameter(&HSTRING::from("mask"), &mask_brush)?;
        let sprite = c.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        let light = c.CreatePointLight()?;
        light.SetCoordinateSpace(&sprite)?;
        light.SetColor(Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        })?;
        light.SetConstantAttenuation(ATTENUATION.0)?;
        light.SetLinearAttenuation(ATTENUATION.1)?;
        light.SetQuadraticAttenuation(ATTENUATION.2)?;
        let height = LIGHT_HEIGHT * scale;
        light.SetOffset(Vector3::new(PARKED, PARKED, height))?;
        light.SetIntensity(0.0)?;
        light.Targets()?.Add(&sprite)?;
        parent.Children()?.InsertAtTop(&sprite)?;
        Ok(Self {
            sprite,
            light,
            height,
            mask,
            mask_shape,
            mask_surface,
            mask_width,
        })
    }
}

fn gradient(
    c: &Compositor,
    from: (f32, f32),
    to: (f32, f32),
    stops: &[(f32, Color)],
) -> Result<CompositionLinearGradientBrush> {
    let brush = c.CreateLinearGradientBrush()?;
    brush.SetMappingMode(CompositionMappingMode::Relative)?;
    brush.SetStartPoint(Vector2::new(from.0, from.1))?;
    brush.SetEndPoint(Vector2::new(to.0, to.1))?;
    let list = brush.ColorStops()?;
    for &(at, color) in stops {
        list.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, color)?)?;
    }
    Ok(brush)
}
