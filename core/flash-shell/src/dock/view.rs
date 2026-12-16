//! One dock window on one monitor: a click-through band along the edge whose glass pill and
//! icons are composed by the GPU. The live glass (behind) and the `DirectComposition` foreground
//! (pill sheen and rim as three pieces, icons, indicators, name tag) move together in the same
//! frame; at rest nothing is drawn or committed.

#![expect(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "geometry code names its axes and corners"
)]

use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR,
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, DCOMPOSITION_BORDER_MODE_HARD,
    IDCompositionRectangleClip, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
    IDCompositionVisual3,
};
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Interface, Result};
use windows_numerics::Matrix3x2;

use super::config::Edge;
use super::effects::{self, MAX_LIFT, Pose};
use super::layout::{self, Layout, Metrics};
use super::model::{IconSource, Item, ItemKind};
use super::paint;
use super::system::Monitor;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::{self, Fill};
use crate::icons::Image;
use crate::ui;
use crate::units::{f, fu, px, size};

mod edit;
mod parts;

pub use parts::prepare;
use parts::{icon_art, window_rect};

/// A visual and its opacity/visibility face.
struct Node {
    v: IDCompositionVisual2,
    v3: IDCompositionVisual3,
}

impl Node {
    fn new(gfx: &Gfx, parent: &IDCompositionVisual2) -> Result<Self> {
        // SAFETY: plain creation and tree insertion on the UI thread's device.
        unsafe {
            let v = gfx.dcomp.CreateVisual()?;
            parent.AddVisual(&v, true, None)?;
            let v3: IDCompositionVisual3 = v.cast()?;
            Ok(Self { v, v3 })
        }
    }

    fn place(&self, m: &Matrix3x2) -> Result<()> {
        // SAFETY: setting a property of a live visual.
        unsafe { self.v.SetTransform2(m) }
    }

    fn show(&self, on: bool) -> Result<()> {
        // SAFETY: setting a property of a live visual.
        unsafe { self.v3.SetVisible(on) }
    }

    fn opacity(&self, o: f32) -> Result<()> {
        // SAFETY: setting a property of a live visual.
        unsafe { self.v3.SetOpacity2(o.clamp(0.0, 1.0)) }
    }

    fn content(&self, s: Option<&IDCompositionSurface>) -> Result<()> {
        // SAFETY: setting the content of a live visual (None clears it).
        unsafe {
            match s {
                Some(surface) => self.v.SetContent(surface),
                None => self.v.SetContent(None::<&windows::core::IUnknown>),
            }
        }
    }

    fn remove(&self, parent: &IDCompositionVisual2) {
        // SAFETY: removing a child from its live parent.
        let _ = unsafe { parent.RemoveVisual(&self.v) };
    }
}

/// A painted surface with its pixel size.
#[derive(Clone)]
pub struct Art {
    surface: IDCompositionSurface,
    w: f32,
    h: f32,
}

fn art<F>(gfx: &Gfx, w: f32, h: f32, paint: F) -> Result<Art>
where
    F: FnOnce(&windows::Win32::Graphics::Direct2D::ID2D1DeviceContext) -> Result<()>,
{
    let (pw, ph) = (size(w), size(h));
    let surface = gfx.surface(pw, ph)?;
    gfx::draw(&surface, pw, ph, paint)?;
    Ok(Art {
        surface,
        w: fu(pw),
        h: fu(ph),
    })
}

/// The icon art of one item at rest size, halfway up and at its largest size: each frame shows the
/// smallest one at least as large as the icon is drawn, so the compositor only ever shrinks it a
/// little and the edges stay as crisp as Direct2D's cubic scaling painted them.
struct IconArt {
    rest: (Art, f32),
    mid: (Art, f32),
    big: (Art, f32),
}

struct Slot {
    key: String,
    icon: Node,
    dot: Node,
    /// The running mark's rounded clip: it morphs the mark's width without a redraw.
    mark: IDCompositionRectangleClip,
    badge: Node,
    art: Option<IconArt>,
    art_id: Option<IconSource>,
    /// What the art was painted from: a loaded bitmap at rest and at the largest size, and that
    /// size, so art painted before its bitmaps arrived (or for another magnification) is redone.
    built: (bool, bool, u32),
    divider: bool,
}

impl Slot {
    fn new(gfx: &Gfx, parent: &IDCompositionVisual2, item: &Item) -> Result<Self> {
        let icon = Node::new(gfx, parent)?;
        let dot = Node::new(gfx, parent)?;
        // SAFETY: a clip object of the UI thread's device, set on our own visual.
        let mark = unsafe {
            let clip = gfx.dcomp.CreateRectangleClip()?;
            dot.v.SetClip(&clip)?;
            clip
        };
        Ok(Self {
            key: item.key.clone(),
            icon,
            dot,
            mark,
            badge: Node::new(gfx, parent)?,
            art: None,
            art_id: None,
            built: (false, false, 0),
            divider: item.kind == ItemKind::Divider,
        })
    }
}

/// What one frame shows, worked out by the dock.
pub struct Scene<'a> {
    /// The items in order.
    pub items: &'a [Item],
    /// Their layout now.
    pub layout: &'a Layout,
    /// Per item: its effect pose (hop, press, jiggle, arrival, departure).
    pub poses: &'a [Pose],
    /// Per item: its running mark as (active share, presence), each 0..1.
    pub marks: &'a [(f32, f32)],
    /// How far the dock has slid away, 0..1.
    pub slide: f32,
    /// The item whose name shows, and the tag opacity.
    pub tag: Option<(usize, f32)>,
    /// The glint light: position in window pixels and intensity.
    pub light: Option<(f32, f32, f32)>,
    /// Whether the pointer is over the band (the click region widens).
    pub hovered: bool,
    /// The dragged item and its main-axis position, if a pin is being dragged.
    pub dragged: Option<(usize, f32)>,
    /// Whether an effect runs (the click region widens so nothing is clipped).
    pub animating: bool,
    /// Customize mode: per item whether it wears a remove badge; `None` when off.
    pub badges: Option<&'a [bool]>,
}

/// One dock window.
pub struct View {
    /// The window.
    pub hwnd: HWND,
    /// Its monitor.
    pub monitor: Monitor,
    /// The edge.
    pub edge: Edge,
    /// Pixel metrics at this monitor's DPI.
    pub metrics: Metrics,
    /// The DPI scale.
    pub scale: f32,
    /// The band's thickness (cross axis) in pixels.
    pub band: f32,
    /// The window's main-axis length in pixels.
    pub span: f32,
    layer: Layer,
    pane: Pane,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    content: Node,
    pill: [Node; 3],
    pill_art: Option<(Art, f32)>,
    slots: Vec<Slot>,
    tag: Node,
    tag_art: Option<(String, Art)>,
    dots: Option<Art>,
    divider_art: Option<Art>,
    region: Option<(i32, i32, i32, i32, bool)>,
    style: (bool, Fill),
    badge_art: Option<Art>,
    done: Node,
    done_art: Option<Art>,
    /// Where the Done button sits now (main axis, distance from the edge, width, height).
    pub done_at: Option<(f32, f32, f32, f32)>,
    away: bool,
    accent: Option<crate::theme::Rgb>,
}

/// The extra room above the pill: magnified icons, the hop and the name tag fit in it.
fn headroom(m: &Metrics, magnification: f32, scale: f32) -> f32 {
    (m.icon * (magnification + MAX_LIFT + 0.12) + 44.0 * scale).ceil()
}

impl View {
    /// Creates the dock window for `monitor` on `edge`.
    pub fn new(
        gfx: &Gfx,
        host: &Host,
        monitor: Monitor,
        edge: Edge,
        icon: f32,
        spacing: f32,
        magnification: f32,
    ) -> Result<Self> {
        let scale = crate::units::scale(monitor.dpi);
        let metrics = Metrics::new(icon, spacing, scale);
        let band = metrics.margin + metrics.thickness + headroom(&metrics, magnification, scale);
        let b = monitor.work;
        let span = if edge.horizontal() {
            f(b.right - b.left)
        } else {
            f(b.bottom - b.top)
        };
        let hwnd = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            WS_POPUP,
            None,
            0,
        )
        .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        prepare(hwnd);
        let (x, y, w, h) = window_rect(&monitor, edge, px(band));
        // SAFETY: placing our own window; DragAcceptFiles registers it for WM_DROPFILES.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            DragAcceptFiles(hwnd, true);
        }
        let layer = host.layer(hwnd)?;
        let mut pane = Pane::new(host, &layer)?;
        pane.set_shadows(math::DOCK_LIFT_SHADOW, math::DOCK_CONTACT_SHADOW);
        // SAFETY: the topmost DirectComposition target of our own window (the glass is behind).
        let (target, root) = unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = gfx.dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            (target, root)
        };
        let content = Node::new(gfx, &root)?;
        let pill = [
            Node::new(gfx, &content.v)?,
            Node::new(gfx, &content.v)?,
            Node::new(gfx, &content.v)?,
        ];
        // SAFETY: setting properties of live visuals.
        unsafe {
            pill[1].v.SetBitmapInterpolationMode(
                DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            )?;
            pill[1].v.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
        }
        let tag = Node::new(gfx, &root)?;
        let done = Node::new(gfx, &root)?;
        Ok(Self {
            hwnd,
            monitor,
            edge,
            metrics,
            scale,
            band,
            span,
            layer,
            pane,
            _target: target,
            root,
            content,
            pill,
            pill_art: None,
            slots: Vec::new(),
            tag,
            tag_art: None,
            dots: None,
            divider_art: None,
            region: None,
            style: (true, Fill::Solid(crate::theme::SHADOW)),
            badge_art: None,
            done,
            done_art: None,
            done_at: None,
            away: false,
            accent: None,
        })
    }

    /// Takes a new icon size, spacing or magnification in place: the same window is resized and
    /// its size-dependent art dropped, so the app bar strip, the composition tree and the icons
    /// already decoded stay. Recreating the window instead released and re-registered the strip
    /// (every maximized window moved twice) and left the dock without icons at the new size.
    pub fn retune(&mut self, icon: f32, spacing: f32, magnification: f32) {
        let metrics = Metrics::new(icon, spacing, self.scale);
        let band =
            metrics.margin + metrics.thickness + headroom(&metrics, magnification, self.scale);
        if metrics == self.metrics && (band - self.band).abs() < 0.5 {
            return;
        }
        self.metrics = metrics;
        self.band = band;
        let (x, y, w, h) = window_rect(&self.monitor, self.edge, px(band));
        // SAFETY: resizing our own window; it keeps its z-order and never takes the foreground.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.region = None;
        // Forces `set_style` to redraw the pill at the new thickness and radius.
        self.pill_art = None;
        for slot in &mut self.slots {
            slot.art = None;
            slot.art_id = None;
        }
    }

    /// The pill's resting start along the main axis (window pixels).
    #[must_use]
    pub fn origin(&self, rest_length: f32) -> f32 {
        layout::centered_origin(self.span, rest_length)
    }

    /// Converts a point on the main axis and a distance from the screen edge to window pixels.
    #[must_use]
    pub fn local(&self, main: f32, cross: f32) -> (f32, f32) {
        match self.edge {
            Edge::Bottom => (main, self.band - cross),
            Edge::Left => (cross, main),
            Edge::Right => (self.band - cross, main),
        }
    }

    /// Converts window pixels to (main axis, distance from the screen edge).
    #[must_use]
    pub fn axes(&self, x: f32, y: f32) -> (f32, f32) {
        match self.edge {
            Edge::Bottom => (x, self.band - y),
            Edge::Left => (y, x),
            Edge::Right => (y, self.band - x),
        }
    }

    /// The window's rectangle on screen.
    #[must_use]
    pub fn screen_rect(&self) -> RECT {
        let (x, y, w, h) = window_rect(&self.monitor, self.edge, px(self.band));
        RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    /// The pill's resting rectangle on screen (for overlap tests and the app bar).
    #[must_use]
    pub fn pill_screen_rect(&self, rest_length: f32) -> RECT {
        let o = self.origin(rest_length);
        let m = &self.metrics;
        let (x0, y0) = self.local(o, m.margin + m.thickness);
        let (x1, y1) = self.local(o + rest_length, m.margin);
        let r = self.screen_rect();
        RECT {
            left: r.left + px(x0.min(x1)),
            top: r.top + px(y0.min(y1)),
            right: r.left + px(x0.max(x1)),
            bottom: r.top + px(y0.max(y1)),
        }
    }

    /// Repaints style-dependent art after a theme, glass or DPI change.
    pub fn set_style(&mut self, host: &Host, dark: bool, fill: Fill) -> Result<()> {
        if self.style == (dark, fill) && self.pill_art.is_some() {
            return Ok(());
        }
        self.style = (dark, fill);
        self.pane.set_lit_rim(Some(dark));
        self.pane
            .set_style(host, fill, self.scale, self.metrics.radius)?;
        self.pill_art = None;
        self.dots = None;
        self.divider_art = None;
        self.tag_art = None;
        self.badge_art = None;
        self.done_art = None;
        for slot in &mut self.slots {
            slot.art = None;
            slot.art_id = None;
        }
        Ok(())
    }

    fn dark(&self) -> bool {
        self.style.0
    }

    /// Makes sure every item has a slot and the shared art exists; `bitmaps` holds decoded icons.
    pub fn sync(
        &mut self,
        gfx: &Gfx,
        items: &[Item],
        bitmaps: &HashMap<(IconSource, u32), Image>,
        failed: &std::collections::HashSet<IconSource>,
        big_px: u32,
    ) -> Result<()> {
        let dark = self.dark();
        let m = self.metrics;
        // Over live glass the composition layer draws the pill's whole light (sheen, rim and the
        // cursor light); the foreground adds nothing on top. Only a solid pill gets painted art.
        let glass = matches!(self.style.1, Fill::Glass(_));
        if glass {
            if self.pill_art.take().is_some() {
                for node in &self.pill {
                    node.content(None)?;
                    node.show(false)?;
                }
            }
        } else if self.pill_art.is_none() {
            let r = m.radius;
            let cap = r.ceil() + 1.0;
            let a = art(gfx, cap * 2.0 + 1.0, m.thickness, |dc| {
                paint::pill(dc, cap * 2.0 + 1.0, m.thickness, r, dark)
            })?;
            for node in &self.pill {
                node.content(Some(&a.surface))?;
            }
            self.pill_art = Some((a, cap));
        }
        if self.dots.is_none() {
            let (w, h) = (
                (layout::INDICATOR.1 * self.scale).ceil() + 2.0,
                (layout::INDICATOR.2 * self.scale).ceil() + 2.0,
            );
            self.dots = Some(art(gfx, w, h, |dc| paint::indicator(dc, w, h, dark))?);
        }
        if self.divider_art.is_none() {
            let long = (26.0 * self.scale).round();
            let (w, h) = if self.edge.horizontal() {
                (3.0, long)
            } else {
                (long, 3.0)
            };
            self.divider_art = Some(art(gfx, w, h, |dc| paint::divider(dc, w, h, dark))?);
        }
        // Keep slots keyed by item so icons survive reorders and running/active flips.
        let mut old: Vec<Slot> = std::mem::take(&mut self.slots);
        for item in items {
            let found = old
                .iter()
                .position(|s| s.key == item.key && s.divider == (item.kind == ItemKind::Divider));
            let slot = if let Some(i) = found {
                old.remove(i)
            } else {
                Slot::new(gfx, &self.content.v, item)?
            };
            self.slots.push(slot);
        }
        for gone in old {
            gone.icon.remove(&self.content.v);
            gone.dot.remove(&self.content.v);
            gone.badge.remove(&self.content.v);
        }
        let rest_px = size(m.icon);
        for (slot, item) in self.slots.iter_mut().zip(items) {
            if slot.divider {
                if let Some(d) = &self.divider_art {
                    slot.icon.content(Some(&d.surface))?;
                }
                continue;
            }
            let rest_img = bitmaps.get(&(item.icon.clone(), rest_px));
            let big_own = bitmaps.get(&(item.icon.clone(), big_px));
            let built = (rest_img.is_some(), big_own.is_some(), big_px);
            if slot.art.is_some() && slot.art_id.as_ref() == Some(&item.icon) && slot.built == built
            {
                continue;
            }
            let big_img = big_own.or(rest_img);
            let drawn = matches!(
                item.icon,
                IconSource::Stack | IconSource::RecycleBin(_) | IconSource::Button(_)
            );
            let fallback = failed.contains(&item.icon);
            if !drawn && !fallback && rest_img.is_none() {
                continue;
            }
            let letter = item.label.chars().next().unwrap_or('?');
            let rest = icon_art(gfx, &item.icon, rest_img, letter, m.icon, self.scale, dark)?;
            let big = icon_art(
                gfx,
                &item.icon,
                big_img,
                letter,
                fu(big_px),
                self.scale,
                dark,
            )?;
            let mid_px = m.icon.midpoint(fu(big_px)).round();
            let mid = icon_art(gfx, &item.icon, big_img, letter, mid_px, self.scale, dark)?;
            slot.icon.content(Some(&rest.0.surface))?;
            slot.art = Some(IconArt { rest, mid, big });
            slot.art_id = Some(item.icon.clone());
            slot.built = built;
        }
        Ok(())
    }

    /// Puts one frame on screen (the caller commits the device).
    #[expect(
        clippy::too_many_lines,
        reason = "one frame of one dock: pill, icons, dots and tag"
    )]
    pub fn render(&mut self, gfx: &Gfx, host: &Host, scene: &Scene) -> Result<()> {
        let m = self.metrics;
        let layout = scene.layout;
        let o = self.origin(layout.rest_length);
        let start = o + layout.start;
        // Slide toward the edge while hiding.
        let shadow_above =
            (math::DOCK_LIFT_SHADOW.blur - math::DOCK_LIFT_SHADOW.offset_y) * self.scale;
        let away = scene.slide.clamp(0.0, 1.0)
            * super::model::hidden_offset(m.margin + m.thickness, shadow_above, self.scale);
        let (sx, sy) = match self.edge {
            Edge::Bottom => (0.0, away),
            Edge::Left => (-away, 0.0),
            Edge::Right => (away, 0.0),
        };
        // SAFETY: setting properties of live visuals.
        unsafe {
            self.root.SetOffsetX2(sx)?;
            self.root.SetOffsetY2(sy)?;
        }
        self.layer.set_offset(sx, sy)?;
        // The pill.
        let (px0, py0) = self.local(start, m.margin + m.thickness);
        let (px1, py1) = self.local(start + layout.length, m.margin);
        let (left, top) = (px0.min(px1), py0.min(py1));
        let (w, h) = ((px1 - px0).abs(), (py1 - py0).abs());
        self.pane.set_rect(left, top, w, h)?;
        self.place_pill(left, top, w, h)?;
        match scene.light {
            Some((lx, ly, intensity)) => self.pane.set_glint(lx - left, ly - top, intensity)?,
            None => self.pane.set_glint(0.0, 0.0, 0.0)?,
        }
        // Icons and indicators.
        for (i, (slot, placed)) in self.slots.iter().zip(&layout.slots).enumerate() {
            let pose = scene.poses.get(i).copied().unwrap_or(Pose::REST);
            let mut main = o + placed.center;
            if let Some((d, at)) = scene.dragged
                && d == i
            {
                main = at;
            }
            if slot.divider {
                if let Some(d) = &self.divider_art {
                    let (cx, cy) = self.local(main, m.margin + m.thickness / 2.0);
                    slot.icon.place(&Matrix3x2::translation(
                        (cx - d.w / 2.0).round(),
                        (cy - d.h / 2.0).round(),
                    ))?;
                    slot.icon.show(true)?;
                }
                slot.dot.show(false)?;
                slot.badge.show(false)?;
                continue;
            }
            let draw = m.icon * placed.scale;
            let lift = pose.lift * m.icon + placed.lift;
            let cross = m.margin + m.pad + draw / 2.0 + lift;
            let (cx, cy) = self.local(main + pose.shift * m.icon, cross);
            if let Some(a) = &slot.art {
                let tier = |t: &(Art, f32)| (t.0.w - t.1 * 2.0) / m.icon.max(1.0);
                let (which, pad) = if placed.scale <= 1.02 {
                    (&a.rest.0, a.rest.1)
                } else if placed.scale <= tier(&a.mid) + 0.02 {
                    (&a.mid.0, a.mid.1)
                } else {
                    (&a.big.0, a.big.1)
                };
                let base = which.w - pad * 2.0;
                slot.icon.content(Some(&which.surface))?;
                let k = draw / base.max(1.0);
                // SAFETY: setting a property of a live visual.
                unsafe {
                    slot.icon.v.SetBitmapInterpolationMode(
                        DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR,
                    )?;
                }
                let snap = (k - 1.0).abs() < 1e-3 && !pose.moving();
                let (cx, cy) = if snap {
                    (
                        (cx - which.w / 2.0).round() + which.w / 2.0,
                        (cy - which.h / 2.0).round() + which.h / 2.0,
                    )
                } else {
                    (cx, cy)
                };
                let [m11, m12, m21, m22, m31, m32] = effects::affine(
                    k * pose.scale_x,
                    k * pose.scale_y,
                    pose.rotation,
                    (which.w / 2.0, which.h / 2.0),
                    (cx, cy),
                );
                slot.icon.place(&Matrix3x2 {
                    M11: m11,
                    M12: m12,
                    M21: m21,
                    M22: m22,
                    M31: m31,
                    M32: m32,
                })?;
                slot.icon.opacity(pose.opacity)?;
                slot.icon.show(pose.opacity > 0.001)?;
            } else {
                slot.icon.show(false)?;
            }
            let (active, presence) = scene.marks.get(i).copied().unwrap_or((0.0, 0.0));
            match &self.dots {
                Some(a) if presence > 0.001 => {
                    slot.dot.content(Some(&a.surface))?;
                    self.place_mark(slot, a, main, active, presence * pose.opacity)?;
                }
                _ => slot.dot.show(false)?,
            }
        }
        self.render_edit(gfx, scene, o, start + layout.length)?;
        self.render_tag(gfx, scene, o)?;
        self.set_region(scene, left, top, w, h);
        let _ = host;
        Ok(())
    }
}
