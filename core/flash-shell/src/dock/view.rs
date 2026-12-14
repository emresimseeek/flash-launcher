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
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR,
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, DCOMPOSITION_BORDER_MODE_HARD,
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2, IDCompositionVisual3,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Interface, Result};
use windows_numerics::Matrix3x2;

use super::config::Edge;
use super::layout::{Layout, Metrics};
use super::model::{IconSource, Item, ItemKind};
use super::paint;
use super::system::Monitor;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::{self, Fill};
use crate::icons::Image;
use crate::ui;
use crate::units::{f, fu, px, size};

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

/// The icon art of one item at rest size and at its largest size.
struct IconArt {
    rest: (Art, f32),
    big: (Art, f32),
}

struct Slot {
    key: String,
    icon: Node,
    dot: Node,
    art: Option<IconArt>,
    art_id: Option<IconSource>,
    divider: bool,
}

/// What one frame shows, worked out by the dock.
pub struct Scene<'a> {
    /// The items in order.
    pub items: &'a [Item],
    /// Their layout now.
    pub layout: &'a Layout,
    /// Per item: the hop lift in icon sizes and the press scale.
    pub lift: &'a [(f32, f32)],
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
    dots: Option<(Art, Art)>,
    divider_art: Option<Art>,
    region: Option<(i32, i32, i32, i32, bool)>,
    style: (bool, Fill),
}

/// The extra room above the pill: magnified icons, the hop and the name tag fit in it.
fn headroom(m: &Metrics, magnification: f32, scale: f32) -> f32 {
    (m.icon * (magnification + 0.38) + 44.0 * scale).ceil()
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
        let pane = Pane::new(host, &layer)?;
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
            style: (true, Fill::Solid([0, 0, 0])),
        })
    }

    /// The pill's resting start along the main axis (window pixels).
    #[must_use]
    pub fn origin(&self, rest_length: f32) -> f32 {
        ((self.span - rest_length) / 2.0).round()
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
        self.pane
            .set_style(host, fill, self.scale, self.metrics.radius)?;
        self.pill_art = None;
        self.dots = None;
        self.divider_art = None;
        self.tag_art = None;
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
        if self.pill_art.is_none() {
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
            let (w, h) = ((16.0 * self.scale).round(), (7.0 * self.scale).round());
            let idle = art(gfx, w, h, |dc| paint::indicator(dc, w, h, false, dark))?;
            let on = art(gfx, w, h, |dc| paint::indicator(dc, w, h, true, dark))?;
            self.dots = Some((idle, on));
        }
        if self.divider_art.is_none() {
            let (w, h) = if self.edge.horizontal() {
                (3.0, m.icon * 0.78)
            } else {
                (m.icon * 0.78, 3.0)
            };
            self.divider_art = Some(art(gfx, w, h, |dc| paint::divider(dc, w, h, dark))?);
        }
        // Keep slots keyed by item so icons survive reorders and running/active flips.
        let mut old: Vec<Slot> = std::mem::take(&mut self.slots);
        for item in items {
            let found = old
                .iter()
                .position(|s| s.key == item.key && s.divider == (item.kind == ItemKind::Divider));
            let slot = match found {
                Some(i) => old.remove(i),
                None => Slot {
                    key: item.key.clone(),
                    icon: Node::new(gfx, &self.content.v)?,
                    dot: Node::new(gfx, &self.content.v)?,
                    art: None,
                    art_id: None,
                    divider: item.kind == ItemKind::Divider,
                },
            };
            self.slots.push(slot);
        }
        for gone in old {
            gone.icon.remove(&self.content.v);
            gone.dot.remove(&self.content.v);
        }
        let rest_px = size(m.icon);
        for (slot, item) in self.slots.iter_mut().zip(items) {
            if slot.divider {
                if let Some(d) = &self.divider_art {
                    slot.icon.content(Some(&d.surface))?;
                }
                continue;
            }
            if slot.art.is_some() && slot.art_id.as_ref() == Some(&item.icon) {
                continue;
            }
            let rest_img = bitmaps.get(&(item.icon.clone(), rest_px));
            let big_img = bitmaps.get(&(item.icon.clone(), big_px)).or(rest_img);
            let drawn = matches!(item.icon, IconSource::Stack | IconSource::RecycleBin(_));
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
            slot.icon.content(Some(&rest.0.surface))?;
            slot.art = Some(IconArt { rest, big });
            slot.art_id = Some(item.icon.clone());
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
        let away = scene.slide.clamp(0.0, 1.0)
            * (m.margin + m.thickness + 12.0 * self.scale + math::shadow_reach() * self.scale);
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
        if let Some((lx, ly, intensity)) = scene.light {
            self.pane.set_glint(lx - left, ly - top, intensity)?;
        }
        // Icons and indicators.
        for (i, (slot, placed)) in self.slots.iter().zip(&layout.slots).enumerate() {
            let item = &scene.items[i];
            let (hop, press) = scene.lift.get(i).copied().unwrap_or((0.0, 1.0));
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
                continue;
            }
            let draw = m.icon * placed.scale * press;
            let lift = hop * m.icon;
            let cross = m.margin + m.pad + draw / 2.0 + lift;
            let (cx, cy) = self.local(main, cross);
            if let Some(a) = &slot.art {
                let (which, pad) = if placed.scale > 1.04 {
                    (&a.big.0, a.big.1)
                } else {
                    (&a.rest.0, a.rest.1)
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
                let tx = cx - which.w * k / 2.0;
                let ty = cy - which.h * k / 2.0;
                let snap = (k - 1.0).abs() < 1e-3;
                let (tx, ty) = if snap {
                    (tx.round(), ty.round())
                } else {
                    (tx, ty)
                };
                slot.icon.place(&Matrix3x2 {
                    M11: k,
                    M12: 0.0,
                    M21: 0.0,
                    M22: k,
                    M31: tx,
                    M32: ty,
                })?;
                slot.icon.show(true)?;
            } else {
                slot.icon.show(false)?;
            }
            match (&self.dots, item.running()) {
                (Some((idle, on)), true) => {
                    let a = if item.active { on } else { idle };
                    slot.dot.content(Some(&a.surface))?;
                    let (dx, dy) = self.local(main, m.margin + m.pad * 0.42);
                    let (aw, ah) = if self.edge.horizontal() {
                        (a.w, a.h)
                    } else {
                        (a.h, a.w)
                    };
                    let rotate = !self.edge.horizontal();
                    let place = if rotate {
                        Matrix3x2 {
                            M11: 0.0,
                            M12: 1.0,
                            M21: -1.0,
                            M22: 0.0,
                            M31: (dx + aw / 2.0).round(),
                            M32: (dy - ah / 2.0).round(),
                        }
                    } else {
                        Matrix3x2::translation((dx - aw / 2.0).round(), (dy - ah / 2.0).round())
                    };
                    slot.dot.place(&place)?;
                    slot.dot.show(true)?;
                }
                _ => slot.dot.show(false)?,
            }
        }
        self.render_tag(gfx, scene, o)?;
        self.set_region(scene, left, top, w, h);
        let _ = host;
        Ok(())
    }

    fn place_pill(&self, left: f32, top: f32, w: f32, h: f32) -> Result<()> {
        let Some((a, cap)) = &self.pill_art else {
            return Ok(());
        };
        let cap = *cap;
        let horizontal = self.edge.horizontal();
        let length = if horizontal { w } else { h };
        let middle = (length - cap * 2.0).max(0.0);
        // The art is painted for a horizontal pill; side docks turn it a quarter.
        let turn = |m: Matrix3x2| -> Matrix3x2 {
            if horizontal {
                m * Matrix3x2::translation(left, top)
            } else {
                m * Matrix3x2 {
                    M11: 0.0,
                    M12: 1.0,
                    M21: -1.0,
                    M22: 0.0,
                    M31: left + w,
                    M32: top,
                }
            }
        };
        let clip = |l: f32, r: f32| D2D_RECT_F {
            left: l,
            top: 0.0,
            right: r,
            bottom: a.h,
        };
        // SAFETY: setting properties of live visuals.
        unsafe {
            self.pill[0].v.SetClip2(&clip(0.0, cap))?;
            self.pill[1].v.SetClip2(&clip(cap, cap + 1.0))?;
            self.pill[2].v.SetClip2(&clip(cap + 1.0, a.w))?;
        }
        self.pill[0].place(&turn(Matrix3x2::identity()))?;
        self.pill[1].place(&turn(Matrix3x2 {
            M11: middle,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: cap - cap * middle,
            M32: 0.0,
        }))?;
        self.pill[2].place(&turn(Matrix3x2::translation(length - a.w, 0.0)))?;
        for p in &self.pill {
            p.show(length >= cap * 2.0)?;
        }
        Ok(())
    }

    fn render_tag(&mut self, gfx: &Gfx, scene: &Scene, origin: f32) -> Result<()> {
        let Some((index, opacity)) = scene.tag else {
            return self.tag.show(false);
        };
        let (Some(item), Some(placed)) = (scene.items.get(index), scene.layout.slots.get(index))
        else {
            return self.tag.show(false);
        };
        if item.label.is_empty() || opacity <= 0.01 {
            return self.tag.show(false);
        }
        let dark = self.dark();
        let wanted = format!("{}|{}", item.label, dark);
        if self.tag_art.as_ref().is_none_or(|(k, _)| *k != wanted) {
            let label = paint::label(&gfx.dwrite, &item.label, self.scale)?;
            let h = (label.height + 11.0 * self.scale).round();
            let w = (label.width + 24.0 * self.scale).round().max(h * 1.6);
            let a = art(gfx, w, h, |dc| paint::tag(dc, &label, w, h, dark))?;
            self.tag.content(Some(&a.surface))?;
            self.tag_art = Some((wanted, a));
        }
        let Some((_, a)) = &self.tag_art else {
            return Ok(());
        };
        let m = self.metrics;
        let main = origin + placed.center;
        let (hop, _) = scene.lift.get(index).copied().unwrap_or((0.0, 1.0));
        let above = m.margin + m.pad + m.icon * placed.scale + hop * m.icon + 9.0 * self.scale;
        let (tw, th) = (a.w, a.h);
        let (x, y) = match self.edge {
            Edge::Bottom => {
                let (cx, cy) = self.local(main, above);
                (cx - tw / 2.0, cy - th)
            }
            Edge::Left => {
                let (cx, cy) = self.local(main, above);
                (cx, cy - th / 2.0)
            }
            Edge::Right => {
                let (cx, cy) = self.local(main, above);
                (cx - tw, cy - th / 2.0)
            }
        };
        let x = x.clamp(
            4.0,
            (if self.edge.horizontal() {
                self.span
            } else {
                self.band
            } - tw
                - 4.0)
                .max(4.0),
        );
        self.tag
            .place(&Matrix3x2::translation(x.round(), y.round()))?;
        self.tag.opacity(opacity)?;
        self.tag.show(true)
    }

    // The window takes clicks only where the dock is: the pill and its shadow at rest, the whole
    // band while hovered, a thin strip at the edge while hidden.
    fn set_region(&mut self, scene: &Scene, left: f32, top: f32, w: f32, h: f32) {
        let reach = (math::shadow_reach() * self.scale).ceil();
        let hidden = scene.slide > 0.98;
        let (l, t, r, b) = if hidden {
            let strip = (2.0 * self.scale).ceil().max(2.0);
            let (ex0, ey0) = self.local(self.origin(scene.layout.rest_length), 0.0);
            let (ex1, ey1) = self.local(
                self.origin(scene.layout.rest_length) + scene.layout.rest_length,
                strip,
            );
            (ex0.min(ex1), ey0.min(ey1), ex0.max(ex1), ey0.max(ey1))
        } else if scene.hovered || scene.dragged.is_some() || scene.slide > 0.01 {
            let (x0, y0) = self.local(0.0, 0.0);
            let (x1, y1) = self.local(self.span, self.band);
            (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
        } else {
            let (bx0, by0) = self.local(0.0, 0.0);
            let (bx1, by1) = self.local(self.span, self.band);
            let (minx, miny, maxx, maxy) = (bx0.min(bx1), by0.min(by1), bx0.max(bx1), by0.max(by1));
            (
                (left - reach).max(minx),
                (top - reach * 0.5).max(miny),
                (left + w + reach).min(maxx),
                (top + h + reach).min(maxy),
            )
        };
        let key = (px(l), px(t), px(r), px(b), hidden);
        if self.region == Some(key) {
            return;
        }
        self.region = Some(key);
        // SAFETY: the region is handed to the system on success (it then owns it), else deleted.
        unsafe {
            let rgn = CreateRectRgn(key.0, key.1, key.2, key.3);
            if hidden {
                // Keep a sliver of the pill area too so a drag can still find the dock.
                let extra = CreateRectRgn(key.0, key.1, key.0 + 1, key.1 + 1);
                let _ = CombineRgn(Some(rgn), Some(rgn), Some(extra), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(extra.0));
            }
            if SetWindowRgn(self.hwnd, Some(rgn), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(rgn.0));
            }
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Paints one icon at `size` pixels with room for its shadow; returns the art and that padding.
fn icon_art(
    gfx: &Gfx,
    source: &IconSource,
    image: Option<&Image>,
    letter: char,
    size_px: f32,
    scale: f32,
    dark: bool,
) -> Result<(Art, f32)> {
    let pad = (4.0 * scale * (size_px / (44.0 * scale)).max(1.0)).ceil();
    let side = size_px + pad * 2.0;
    let a = art(gfx, side, side, |dc| match (source, image) {
        (IconSource::Stack, _) => paint::stack_glyph(dc, pad, pad, size_px),
        (IconSource::RecycleBin(full), _) => paint::recycle_glyph(dc, pad, pad, size_px, *full),
        (_, Some(img)) => {
            let bmp = gfx::bitmap(dc, img.width, img.height, &img.pixels, img.width * 4)?;
            paint::icon(
                dc,
                &bmp,
                (fu(img.width), fu(img.height)),
                (pad, pad, size_px),
                scale,
                img.dark_mono && dark,
            )
        }
        _ => paint::app_glyph(&gfx.dwrite, dc, pad, pad, size_px, letter),
    })?;
    Ok((a, pad))
}

/// The band's window rectangle (x, y, w, h) along `edge` of `m`'s work area, so a visible
/// taskbar or another app bar is never covered (a hidden taskbar gives its strip back).
fn window_rect(m: &Monitor, edge: Edge, band: i32) -> (i32, i32, i32, i32) {
    let b = m.work;
    match edge {
        Edge::Bottom => (b.left, b.bottom - band, b.right - b.left, band),
        Edge::Left => (b.left, b.top, band, b.bottom - b.top),
        Edge::Right => (b.right - band, b.top, band, b.bottom - b.top),
    }
}

/// DWM setup for a composition-only window: host backdrop allowed, no corner rounding, no border.
pub fn prepare(hwnd: HWND) {
    let on: u32 = 1;
    let corner = DWMWCP_DONOTROUND;
    let none: u32 = 0xFFFF_FFFE;
    // SAFETY: each attribute gets a value of its documented size; failures leave the default.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const none).cast(), 4);
    }
}
