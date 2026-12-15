//! Live glass on `Windows.UI.Composition`, behind each shell window's `DirectComposition`
//! foreground (`CreateDesktopWindowTarget(hwnd, false)`; `DirectComposition` holds the topmost
//! target of the same window).
//!
//! One [`Pane`] is a rounded surface: two soft shadows, the glass body (host backdrop -> blur ->
//! saturation -> readability curve -> tint) clipped to its rounded rectangle, and a rim glint
//! that follows the cursor. Shadows are pre-blurred once into nine-slice surfaces and the glint is
//! a stroked shape, so a resize only changes sizes and never redraws anything.

use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush, CompositionDrawingSurface, CompositionGraphicsDevice, CompositionMappingMode,
    CompositionNineGridBrush, CompositionRadialGradientBrush, CompositionRoundedRectangleGeometry,
    Compositor, ContainerVisual, ShapeVisual, SpriteVisual,
};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1Shadow, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_VECTOR4,
    D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Image,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
};
use windows::core::{HSTRING, Interface, Result};
use windows_numerics::{Vector2, Vector3};

use super::effects;
use super::math::{self, CONTACT_SHADOW, Fill, LIFT_SHADOW, Recipe, Shadow};
use super::rim::Rim;
use crate::gfx::{self, Gfx};
use crate::theme;
use crate::units;

/// How far the cursor glint reaches along the rim, in DIPs.
pub const GLINT_REACH: f32 = 120.0;

/// The compositor of the UI thread and the Direct2D-backed device its surfaces draw with.
pub struct Host {
    /// The thread's compositor (needs a dispatcher queue on this thread).
    pub compositor: Compositor,
    graphics: CompositionGraphicsDevice,
}

impl Host {
    /// Creates the compositor; the calling thread must already own a dispatcher queue.
    pub fn new(gfx: &Gfx) -> Result<Self> {
        let compositor = Compositor::new()?;
        let interop: ICompositorInterop = compositor.cast()?;
        // SAFETY: `gfx.d2d` is a live Direct2D device; the graphics device keeps its own reference.
        let graphics = unsafe { interop.CreateGraphicsDevice(&gfx.d2d)? };
        Ok(Self {
            compositor,
            graphics,
        })
    }

    /// The glass layer of `hwnd`, behind its `DirectComposition` content.
    pub fn layer(&self, hwnd: HWND) -> Result<Layer> {
        let interop: ICompositorDesktopInterop = self.compositor.cast()?;
        // SAFETY: `hwnd` is a live window of this thread; false = behind the topmost target.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };
        let root = self.compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok(Layer {
            _target: target,
            root,
        })
    }

    fn surface(&self, w: u32, h: u32) -> Result<CompositionDrawingSurface> {
        self.graphics.CreateDrawingSurface(
            Size {
                Width: units::fu(w.max(1)),
                Height: units::fu(h.max(1)),
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )
    }

    /// A nine-slice brush of `spec`'s soft shadow under a rounded rectangle of radius `r` px,
    /// blurred once; returns the brush and how far the shadow reaches past the shape.
    fn shadow_grid(
        &self,
        r: f32,
        spec: Shadow,
        scale: f32,
    ) -> Result<(CompositionNineGridBrush, f32)> {
        let sigma = (spec.blur * scale / 2.6).max(0.5);
        let reach = (sigma * 3.0).ceil() + 1.0;
        let core = r.ceil().max(1.0);
        let inset = core + reach;
        let side = units::size(inset * 2.0 + 2.0);
        let shape = units::size(core * 2.0 + 2.0);
        let surface = self.surface(side, side)?;
        let [alpha, red, green, blue] = spec.argb;
        paint(&surface, |dc| {
            // SAFETY: a temporary target bitmap on the same context, restored before the shadow is drawn.
            unsafe {
                let original = dc.GetTarget()?;
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                    colorContext: std::mem::ManuallyDrop::new(None),
                };
                let mask = dc.CreateBitmap(
                    D2D_SIZE_U {
                        width: shape,
                        height: shape,
                    },
                    None,
                    0,
                    &raw const props,
                )?;
                let saved = {
                    let mut m = windows_numerics::Matrix3x2::default();
                    dc.GetTransform(&raw mut m);
                    m
                };
                dc.SetTarget(&mask);
                dc.SetTransform(&windows_numerics::Matrix3x2::identity());
                dc.Clear(Some(&gfx::rgba(0, 0, 0, 0.0)));
                let s = units::fu(shape);
                dc.FillRoundedRectangle(
                    &rounded(0.0, 0.0, s, s, r),
                    &solid_brush(dc, crate::theme::SHADOW, 1.0)?,
                );
                dc.SetTarget(&original);
                dc.SetTransform(&raw const saved);
                let effect = dc.CreateEffect(&CLSID_D2D1Shadow)?;
                effect.SetInput(0, &mask, true);
                effect.SetValue(0, D2D1_PROPERTY_TYPE_FLOAT, &sigma.to_le_bytes())?;
                let rgba: Vec<u8> = [
                    f32::from(red) / 255.0,
                    f32::from(green) / 255.0,
                    f32::from(blue) / 255.0,
                    f32::from(alpha) / 255.0,
                ]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
                effect.SetValue(1, D2D1_PROPERTY_TYPE_VECTOR4, &rgba)?;
                let out: ID2D1Image = effect.GetOutput()?;
                dc.DrawImage(
                    &out,
                    Some(&Vector2::new(reach, reach)),
                    None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    D2D1_COMPOSITE_MODE_SOURCE_OVER,
                );
            }
            Ok(())
        })?;
        let source = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        let grid = self.compositor.CreateNineGridBrush()?;
        grid.SetSource(&source)?;
        grid.SetInsets(inset)?;
        Ok((grid, reach))
    }
}

/// The glass layer of one window.
pub struct Layer {
    _target: DesktopWindowTarget,
    root: ContainerVisual,
}

impl Layer {
    /// A soft glow under every pane of the layer (the island's ambient light).
    pub fn glow(&self, host: &Host) -> Result<Glow> {
        let c = &host.compositor;
        let sprite = c.CreateSpriteVisual()?;
        let brush = c.CreateRadialGradientBrush()?;
        let stops = brush.ColorStops()?;
        let mut held = Vec::new();
        for offset in [0.0_f32, 0.55, 1.0] {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(offset, Color::default())?;
            stops.Append(&stop)?;
            held.push(stop);
        }
        sprite.SetBrush(&brush)?;
        sprite.SetOpacity(0.0)?;
        self.root.Children()?.InsertAtBottom(&sprite)?;
        Ok(Glow {
            sprite,
            stops: held,
        })
    }

    /// Moves every pane of the layer by `(x, y)` pixels (the dock sliding away).
    pub fn set_offset(&self, x: f32, y: f32) -> Result<()> {
        self.root.SetOffset(Vector3::new(x, y, 0.0))
    }
}

/// A radial sheen in one colour that fades to nothing at its edge, never past [`theme::GLOW_MAX`].
pub struct Glow {
    sprite: SpriteVisual,
    stops: Vec<windows::UI::Composition::CompositionColorGradientStop>,
}

impl Glow {
    /// Places the glow over the window-pixel rectangle `(x, y, w, h)` in `rgb` at `strength` 0..1.
    pub fn set(
        &self,
        (x, y, w, h): (f32, f32, f32, f32),
        rgb: [u8; 3],
        strength: f32,
    ) -> Result<()> {
        self.sprite.SetOffset(Vector3::new(x, y, 0.0))?;
        self.sprite.SetSize(Vector2::new(w.max(0.0), h.max(0.0)))?;
        for (stop, alpha) in self
            .stops
            .iter()
            .zip([theme::GLOW_MAX, theme::GLOW_MAX * 0.4, 0.0])
        {
            stop.SetColor(Color {
                A: crate::units::byte(alpha),
                R: rgb[0],
                G: rgb[1],
                B: rgb[2],
            })?;
        }
        self.sprite.SetOpacity(strength.clamp(0.0, 1.0))
    }
}

/// One rounded glass surface.
pub struct Pane {
    root: ContainerVisual,
    lift: SpriteVisual,
    contact: SpriteVisual,
    body: SpriteVisual,
    glint: ShapeVisual,
    rim: CompositionRoundedRectangleGeometry,
    spot: CompositionRadialGradientBrush,
    clip: CompositionRoundedRectangleGeometry,
    reach: [(f32, f32); 2],
    rim_width: f32,
    style: Option<(Fill, u32, u32)>,
    size: (f32, f32),
    shadows: [Shadow; 2],
    lit_rim: Option<bool>,
    light: Option<Rim>,
}

impl Pane {
    /// A pane on top of `layer`'s earlier panes.
    pub fn new(host: &Host, layer: &Layer) -> Result<Self> {
        let c = &host.compositor;
        let root = c.CreateContainerVisual()?;
        let lift = c.CreateSpriteVisual()?;
        let contact = c.CreateSpriteVisual()?;
        let body = c.CreateSpriteVisual()?;
        let glint = c.CreateShapeVisual()?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
        let rim = c.CreateRoundedRectangleGeometry()?;
        let spot = c.CreateRadialGradientBrush()?;
        spot.SetMappingMode(CompositionMappingMode::Absolute)?;
        let stops = spot.ColorStops()?;
        for (offset, alpha) in [(0.0, 235u8), (0.38, 120), (1.0, 0)] {
            stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(
                offset,
                Color {
                    A: alpha,
                    R: theme::GLINT[0],
                    G: theme::GLINT[1],
                    B: theme::GLINT[2],
                },
            )?)?;
        }
        let shape = c.CreateSpriteShapeWithGeometry(&rim)?;
        shape.SetStrokeBrush(&spot)?;
        glint.Shapes()?.Append(&shape)?;
        glint.SetOpacity(0.0)?;
        let children = root.Children()?;
        children.InsertAtTop(&lift)?;
        children.InsertAtTop(&contact)?;
        children.InsertAtTop(&body)?;
        children.InsertAtTop(&glint)?;
        layer.root.Children()?.InsertAtTop(&root)?;
        Ok(Self {
            root,
            lift,
            contact,
            body,
            glint,
            rim,
            spot,
            clip,
            reach: [(0.0, 0.0); 2],
            rim_width: 1.0,
            style: None,
            size: (0.0_f32, 0.0),
            shadows: [LIFT_SHADOW, CONTACT_SHADOW],
            lit_rim: None,
            light: None,
        })
    }

    /// Gives the pane its own lift and contact shadows (applied by the next [`Self::set_style`]).
    pub fn set_shadows(&mut self, lift: Shadow, contact: Shadow) {
        if self.shadows != [lift, contact] {
            self.shadows = [lift, contact];
            self.style = None;
        }
    }

    /// Lights the pane's glass with a sheen, a static rim and a cursor light (see [`Rim`]) for a
    /// `dark` or light theme; `None` keeps the plain spot glint. Applied by the next
    /// [`Self::set_style`].
    pub fn set_lit_rim(&mut self, dark: Option<bool>) {
        if self.lit_rim != dark {
            self.lit_rim = dark;
            self.style = None;
        }
    }

    /// Applies `fill` at `scale` with corner `radius` (pixels); rebuilds brushes only on a change.
    pub fn set_style(&mut self, host: &Host, fill: Fill, scale: f32, radius: f32) -> Result<()> {
        let key = (fill, scale.to_bits(), radius.to_bits());
        if self.style == Some(key) {
            return Ok(());
        }
        self.style = Some(key);
        let c = &host.compositor;
        self.clip.SetCornerRadius(Vector2::new(radius, radius))?;
        // OLED black floats on nothing: no shadow can show on a black screen anyway.
        let shadows = !matches!(fill, Fill::Solid(crate::theme::SHADOW));
        let [lift_spec, contact_spec] = self.shadows;
        for (i, (sprite, spec)) in [(&self.lift, lift_spec), (&self.contact, contact_spec)]
            .into_iter()
            .enumerate()
        {
            let (grid, reach) = host.shadow_grid(radius, spec, scale)?;
            sprite.SetBrush(&grid)?;
            sprite.SetIsVisible(shadows)?;
            self.reach[i] = (reach, spec.offset_y * scale);
        }
        self.rim_width = math::rim_width(scale);
        self.rim.SetCornerRadius(Vector2::new(
            (radius - self.rim_width / 2.0).max(0.0),
            (radius - self.rim_width / 2.0).max(0.0),
        ))?;
        let reach = GLINT_REACH * scale;
        self.spot.SetEllipseRadius(Vector2::new(reach, reach))?;
        self.light = None;
        match fill {
            Fill::Glass(recipe) => {
                self.body.SetBrush(&glass_brush(c, &recipe)?)?;
                if let Some(dark) = self.lit_rim {
                    self.light = Some(Rim::new(
                        host,
                        &self.root,
                        dark,
                        scale,
                        radius,
                        recipe.edge_glow,
                    )?);
                }
                let spot = recipe.edge_glow > 0.05 && !self.light.as_ref().is_some_and(Rim::lit);
                self.glint.SetIsVisible(spot)?;
            }
            Fill::Solid(rgb) => {
                self.body
                    .SetBrush(&c.CreateColorBrushWithColor(opaque(rgb))?)?;
                self.glint.SetIsVisible(false)?;
            }
        }
        let (w, h) = self.size;
        self.size = (-1.0, -1.0);
        self.resize(w, h)
    }

    /// Changes only the corner radius of the body and rim (the shadows keep theirs), cheap enough
    /// for every frame of a morph.
    pub fn set_corner(&self, radius: f32) -> Result<()> {
        let r = radius.max(0.0);
        self.clip.SetCornerRadius(Vector2::new(r, r))?;
        let inner = (r - self.rim_width / 2.0).max(0.0);
        if let Some(lit) = &self.light {
            lit.set_corner(r)?;
        }
        self.rim.SetCornerRadius(Vector2::new(inner, inner))
    }

    /// Places the pane at `(x, y)` with size `w` x `h`, in window pixels.
    pub fn set_rect(&mut self, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        self.root.SetOffset(Vector3::new(x, y, 0.0))?;
        self.resize(w.max(0.0), h.max(0.0))
    }

    fn resize(&mut self, w: f32, h: f32) -> Result<()> {
        if self.size == (w, h) {
            return Ok(());
        }
        self.size = (w, h);
        let size = Vector2::new(w, h);
        self.root.SetSize(size)?;
        self.body.SetSize(size)?;
        self.clip.SetSize(size)?;
        for (sprite, (reach, drop)) in [(&self.lift, self.reach[0]), (&self.contact, self.reach[1])]
        {
            sprite.SetOffset(Vector3::new(-reach, -reach + drop, 0.0))?;
            sprite.SetSize(Vector2::new(w + reach * 2.0, h + reach * 2.0))?;
        }
        self.glint.SetSize(size)?;
        let half = self.rim_width / 2.0;
        self.rim.SetOffset(Vector2::new(half, half))?;
        self.rim.SetSize(Vector2::new(
            (w - self.rim_width).max(0.0),
            (h - self.rim_width).max(0.0),
        ))?;
        if let Some(lit) = &self.light {
            lit.resize(w, h)?;
        }
        Ok(())
    }

    /// Moves the rim glint to the cursor at `(x, y)` (pane pixels) at `strength` 0..1.
    pub fn set_glint(&self, x: f32, y: f32, strength: f32) -> Result<()> {
        if let Some(lit) = self.light.as_ref().filter(|l| l.lit()) {
            return lit.set_light(x, y, strength);
        }
        self.spot.SetEllipseCenter(Vector2::new(x, y))?;
        self.glint
            .SetOpacity(strength.clamp(0.0, 1.0) * math::EDGE_GLOW)
    }

    /// Shows or hides the whole pane.
    pub fn set_visible(&self, visible: bool) -> Result<()> {
        self.root.SetIsVisible(visible)
    }

    /// Fades the whole pane (0..1).
    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        self.root.SetOpacity(opacity.clamp(0.0, 1.0))
    }
}

/// The glass body brush: the frosted, saturated, readability-curved backdrop under the tint.
fn glass_brush(comp: &Compositor, recipe: &Recipe) -> Result<CompositionBrush> {
    let weight = recipe.tint_weight.clamp(0.0, 1.0);
    let saturated = |name: &str| -> Result<IGraphicsEffectSource> {
        let blurred = effects::gaussian_blur(effects::source(name)?, recipe.blur_sigma);
        effects::as_source(&effects::color_matrix(
            effects::as_source(&blurred)?,
            math::body_matrix([0.0, 1.0, 0.0, 0.0], recipe.saturation),
        ))
    };
    let (shaped, backdrops) = if recipe.exact_curve {
        // The true quadratic multiplies the curved image by itself, so two identical blurred,
        // saturated copies of the backdrop feed the arithmetic composite (one node cannot feed
        // both inputs). Saturation is a colour matrix so it can go past 1. The dark curve leaves
        // alpha under 1; the straight matrix makes it opaque without dividing the colour by it.
        let curved = effects::arithmetic(
            saturated("backdrop")?,
            saturated("backdrop2")?,
            recipe.curve,
        );
        (
            effects::color_matrix_straight(effects::as_source(&curved)?, effects::OPAQUE),
            &["backdrop", "backdrop2"][..],
        )
    } else {
        // One blur pass: the readability curve as its straight line through the same end points,
        // folded with the saturation into the matrix that makes the result opaque.
        let blurred = effects::gaussian_blur(effects::source("backdrop")?, recipe.blur_sigma);
        (
            effects::color_matrix(
                effects::as_source(&blurred)?,
                math::body_matrix(recipe.curve, recipe.saturation),
            ),
            &["backdrop"][..],
        )
    };
    let body = effects::arithmetic(
        effects::as_source(&shaped)?,
        effects::source("tint")?,
        [0.0, 1.0 - weight, weight, 0.0],
    );
    let brush = comp.CreateEffectFactory(&body)?.CreateBrush()?;
    for name in backdrops {
        brush.SetSourceParameter(&HSTRING::from(*name), &comp.CreateHostBackdropBrush()?)?;
    }
    brush.SetSourceParameter(
        &HSTRING::from("tint"),
        &comp.CreateColorBrushWithColor(opaque(recipe.tint))?,
    )?;
    brush.cast()
}

/// An opaque composition colour.
fn opaque([red, green, blue]: [u8; 3]) -> Color {
    Color {
        A: 255,
        R: red,
        G: green,
        B: blue,
    }
}

fn paint<F>(surface: &CompositionDrawingSurface, draw: F) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
{
    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
    let mut offset = POINT::default();
    // SAFETY: BeginDraw hands out a context valid until EndDraw, which always runs below.
    unsafe {
        let dc: ID2D1DeviceContext = interop.BeginDraw(None, &raw mut offset)?;
        dc.SetTransform(&windows_numerics::Matrix3x2::translation(
            units::f(offset.x),
            units::f(offset.y),
        ));
        dc.Clear(Some(&gfx::rgba(0, 0, 0, 0.0)));
        let painted = draw(&dc);
        let ended = interop.EndDraw();
        painted.and(ended)
    }
}

fn solid_brush(
    dc: &ID2D1DeviceContext,
    rgb: [u8; 3],
    a: f32,
) -> Result<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush> {
    // SAFETY: plain brush creation on a live context.
    unsafe { dc.CreateSolidColorBrush(&gfx::rgba(rgb[0], rgb[1], rgb[2], a), None) }
}

fn rounded(l: f32, t: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: l,
            top: t,
            right: r,
            bottom: b,
        },
        radiusX: radius,
        radiusY: radius,
    }
}
