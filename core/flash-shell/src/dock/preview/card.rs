//! The preview popup: a glass window above the dock with one card per window of an app, each a
//! title bar (icon, title, close button) over a live DWM thumbnail. It never takes the
//! foreground, so hovering it leaves the user's window focused; the dock closes it when the
//! pointer leaves, on Escape, on a click elsewhere and when the foreground changes. Titles are
//! shown on screen, never logged.

#![expect(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    reason = "one popup built in one place from its geometry, which names its corners and axes"
)]

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionTarget, IDCompositionVisual2, IDCompositionVisual3,
};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmFlush, DwmQueryThumbnailSourceSize,
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowTextW, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::Result;
use windows_numerics::Matrix4x4;

use super::layout::{self, CardRects, Plan, Rect};
use super::paint::{self, Scene, Title};
use super::peek::Peek;
use crate::dock::paint as dock_paint;
use crate::dock::view::prepare;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::{self, Fill};
use crate::icons::Image;
use crate::ui::{self, Mouse};
use crate::units::{f, px, size};

/// What a pointer event on the popup asks of the dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do.
    Stay,
    /// Bring this window forward, or minimize it when it already is; the popup closes.
    Activate(isize),
    /// Close this window; the popup stays and loses that card when the window is gone.
    Close(isize),
    /// A click on no card: the popup closes.
    Dismiss,
}

/// The app whose windows the popup shows.
pub struct Source<'a> {
    /// The dock view (monitor) it opens on.
    pub view: usize,
    /// The dock item's key.
    pub key: &'a str,
    /// The app's windows, in dock order.
    pub windows: &'a [isize],
    /// The app's icon.
    pub icon: Option<&'a Image>,
}

/// Where the popup goes and how it looks.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    /// The point (screen pixels) the popup opens from: its bottom edge sits there above a bottom
    /// dock, its near edge beside a side dock.
    pub anchor: POINT,
    /// Which side of the anchor it opens on.
    pub side: layout::Side,
    /// The monitor's work area.
    pub work: RECT,
    /// Pixels per DIP on that monitor.
    pub scale: f32,
    /// Dark theme.
    pub dark: bool,
    /// The glass fill (the dock's own).
    pub fill: Fill,
}

/// An open preview.
pub struct Preview {
    /// Its window.
    pub hwnd: HWND,
    /// The dock view it belongs to.
    pub view: usize,
    /// The dock item it belongs to.
    pub key: String,
    /// The windows it was opened for (all of them, including those on the badge).
    pub windows: Vec<isize>,
    plan: Plan,
    margin: f32,
    thumbs: Vec<isize>,
    hover: Option<(usize, bool)>,
    scale: f32,
    dark: bool,
    peek: Option<Peek>,
    _layer: Layer,
    _pane: Pane,
    _target: IDCompositionTarget,
    _content: IDCompositionVisual2,
    lit: IDCompositionVisual3,
}

fn window_title(window: isize) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer outlives the call; a stale handle returns 0.
    let n = unsafe { GetWindowTextW(HWND(window as *mut _), &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0)])
}

/// The size DWM reports for a thumbnail's source, after one flush if it is not ready yet.
fn source_size(thumb: isize) -> (f32, f32) {
    let read = || {
        // SAFETY: a registered thumbnail; the query only reads its size.
        let s = unsafe { DwmQueryThumbnailSourceSize(thumb) }.unwrap_or_default();
        (s.cx.max(0), s.cy.max(0))
    };
    let mut s = read();
    if s.0 == 0 || s.1 == 0 {
        // SAFETY: waits for the next composition pass; no arguments.
        let _ = unsafe { DwmFlush() };
        s = read();
    }
    (f(s.0), f(s.1))
}

fn show_thumb(thumb: isize, (l, t, r, b): Rect) {
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_VISIBLE
            | DWM_TNP_OPACITY
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: RECT {
            left: px(l),
            top: px(t),
            right: px(r),
            bottom: px(b),
        },
        rcSource: RECT::default(),
        opacity: 255,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
    };
    // SAFETY: `props` is complete and outlives the call.
    let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &raw const props) };
}

/// A thumbnail rectangle for a card whose window gave no thumbnail.
const EMPTY: Rect = (0.0, 0.0, 0.0, 0.0_f32);

fn offset(r: Rect, m: f32) -> Rect {
    (r.0 + m, r.1 + m, r.2 + m, r.3 + m)
}

impl Preview {
    /// Opens the popup for `source` at `place`.
    pub fn open(gfx: &Gfx, host: &Host, source: &Source, place: Place) -> Result<Self> {
        let Place {
            anchor,
            side,
            work,
            scale,
            dark,
            fill,
        } = place;
        let edge = (layout::EDGE * scale).round();
        let room = f(work.right - work.left) - edge * 2.0;
        let plan = layout::plan(source.windows.len(), scale, room);
        // The window keeps room around the glass for its shadow.
        let margin = (math::shadow_reach() * scale).ceil();
        let (w, h) = (px(plan.width), px(plan.height));
        let (x, y) = layout::place_on(
            side,
            (anchor.x, anchor.y),
            (w, h),
            (work.left, work.top, work.right, work.bottom),
            px(edge),
        );
        let m = px(margin);
        let (ww, wh) = (w + m * 2, h + m * 2);
        let hwnd = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
            WS_POPUP,
            None,
            0,
        )
        .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        // Everything below may fail; the window must not outlive a failed open.
        let mut guard = Guard(Some(hwnd), Vec::new());
        prepare(hwnd);
        let layer = host.layer(hwnd)?;
        let mut pane = Pane::new(host, &layer)?;
        pane.set_shadows(math::DOCK_LIFT_SHADOW, math::DOCK_CONTACT_SHADOW);
        pane.set_lit_rim(Some(dark));
        pane.set_style(host, fill, scale, (layout::POPUP_RADIUS * scale).round())?;
        pane.set_rect(margin, margin, plan.width, plan.height)?;
        let cards: Vec<CardRects> = plan
            .cards
            .iter()
            .map(|c| CardRects {
                card: offset(c.card, margin),
                icon: offset(c.icon, margin),
                title: offset(c.title, margin),
                close: offset(c.close, margin),
                thumb: offset(c.thumb, margin),
            })
            .collect();
        let mut thumbs = Vec::with_capacity(cards.len());
        let mut fitted = Vec::with_capacity(cards.len());
        let mut titles: Vec<Title> = Vec::with_capacity(cards.len());
        for (c, &window) in cards.iter().zip(source.windows) {
            // SAFETY: a thumbnail of another top-level window into our own top-level window;
            // unregistered in Drop (or by the guard if this open fails).
            let thumb = unsafe { DwmRegisterThumbnail(hwnd, HWND(window as *mut _)) }.unwrap_or(0);
            guard.1.push(thumb);
            let rect = if thumb == 0 {
                EMPTY
            } else {
                let r = layout::fit_thumb(source_size(thumb), c.thumb);
                show_thumb(thumb, r);
                r
            };
            thumbs.push(thumb);
            fitted.push(rect);
            titles.push(paint::title(
                &gfx.dwrite,
                &window_title(window),
                c.title.2 - c.title.0,
                c.title.3 - c.title.1,
                scale,
            )?);
        }
        let more_label = match plan.more {
            Some((_, n)) => Some(dock_paint::label(&gfx.dwrite, &format!("+{n}"), scale)?),
            None => None,
        };
        let more = plan
            .more
            .and_then(|(r, _)| more_label.as_ref().map(|l| (offset(r, margin), l)));
        // SAFETY: the topmost DirectComposition target of our own window.
        let (target, tree) = unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let tree = gfx.dcomp.CreateVisual()?;
            target.SetRoot(&tree)?;
            (target, tree)
        };
        let (pw, ph) = (size(f(ww)), size(f(wh)));
        let surface = gfx.surface(pw, ph)?;
        let scene = Scene {
            cards: &cards,
            titles: &titles,
            thumbs: &fitted,
            icon: source.icon,
            more,
            scale,
            dark,
        };
        gfx::draw(&surface, pw, ph, |dc| paint::base(dc, &scene))?;
        // SAFETY: building the visual tree of our own window: the hover layer under the cards'
        // static layer (whose wells are faint, so the highlight shows through).
        let (content, lit) = unsafe {
            let lit = gfx.dcomp.CreateVisual()?;
            tree.AddVisual(&lit, true, None)?;
            let content = gfx.dcomp.CreateVisual()?;
            content.SetContent(&surface)?;
            tree.AddVisual(&content, true, None)?;
            let lit3: IDCompositionVisual3 = windows::core::Interface::cast(&lit)?;
            lit3.SetVisible(false)?;
            gfx.dcomp.Commit()?;
            (content, lit3)
        };
        // SAFETY: showing our own window on top without activating it.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x - m,
                y - m,
                ww,
                wh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        guard.0 = None;
        guard.1.clear();
        let mut plan = plan;
        plan.cards = cards;
        Ok(Self {
            hwnd,
            view: source.view,
            key: source.key.to_owned(),
            windows: source.windows.to_vec(),
            plan,
            margin,
            thumbs,
            hover: None,
            scale,
            dark,
            peek: None,
            _layer: layer,
            _pane: pane,
            _target: target,
            _content: content,
            lit,
        })
    }

    /// Whether `(x, y)` (client pixels) is on the glass, not in the shadow room around it.
    #[must_use]
    pub fn on_glass(&self, x: f32, y: f32) -> bool {
        let m = self.margin;
        layout::inside((m, m, m + self.plan.width, m + self.plan.height), x, y)
    }

    /// The window under the pointer's card, if any.
    #[must_use]
    pub fn hovered_window(&self) -> Option<isize> {
        self.hover.and_then(|(i, _)| self.windows.get(i).copied())
    }

    /// Whether a peek is on screen.
    #[must_use]
    pub fn peeking(&self) -> bool {
        self.peek.is_some()
    }

    /// The peek's veil window, if one is on screen.
    #[must_use]
    pub fn peek_hwnd(&self) -> Option<HWND> {
        self.peek.as_ref().map(|p| p.hwnd)
    }

    /// Peeks the hovered card's window (`on`), or ends the peek. The popup is put back above the
    /// veil; the caller raises the docks.
    pub fn set_peek(&mut self, gfx: &Gfx, on: bool) {
        let want = if on { self.hovered_window() } else { None };
        if self.peek.as_ref().map(|p| p.window) == want {
            return;
        }
        self.peek = None;
        if let Some(w) = want {
            self.peek = Peek::show(gfx, w);
            if self.peek.is_some() {
                // SAFETY: re-ordering our own window above the veil, without activating it.
                let _ = unsafe {
                    SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    )
                };
            }
        }
    }

    fn set_hover(&mut self, gfx: &Gfx, next: Option<(usize, bool)>) {
        if next == self.hover {
            return;
        }
        self.hover = next;
        let drawn = next.and_then(|(i, on_close)| {
            let c = self.plan.cards.get(i)?;
            let (l, t, r, b) = c.card;
            let (w, h) = (r - l, b - t);
            let close = (c.close.0 - l, c.close.1 - t, c.close.2 - l, c.close.3 - t);
            let surface = gfx.surface(size(w), size(h)).ok()?;
            let (scale, dark) = (self.scale, self.dark);
            gfx::draw(&surface, size(w), size(h), |dc| {
                paint::hover(dc, (w, h), close, on_close, scale, dark)
            })
            .ok()?;
            Some((surface, l, t))
        });
        // SAFETY: setting properties of a live visual, then committing.
        unsafe {
            match drawn {
                Some((surface, l, t)) => {
                    let _ = self.lit.SetContent(&surface);
                    let _ = self.lit.SetTransform2(&Matrix4x4::translation(l, t, 0.0));
                    let _ = self.lit.SetVisible(true);
                }
                None => {
                    let _ = self.lit.SetVisible(false);
                }
            }
            let _ = gfx.dcomp.Commit();
        }
    }

    /// A pointer event in client pixels. Returns what the dock must do and whether the hovered
    /// card changed (the peek follows it).
    pub fn on_mouse(&mut self, gfx: &Gfx, kind: Mouse, x: i32, y: i32) -> (Outcome, bool) {
        let (fx, fy) = (f(x), f(y));
        let at = layout::card_at(&self.plan, fx, fy);
        let next = at.map(|i| {
            let on_close = self
                .plan
                .cards
                .get(i)
                .is_some_and(|c| layout::inside(c.close, fx, fy));
            (i, on_close)
        });
        let before = self.hover.map(|h| h.0);
        self.set_hover(gfx, next);
        let changed = before != at;
        let outcome = match kind {
            Mouse::LeftUp => match next {
                Some((i, true)) => Outcome::Close(self.windows[i]),
                Some((i, false)) => Outcome::Activate(self.windows[i]),
                None if self.on_glass(fx, fy) => Outcome::Stay,
                None => Outcome::Dismiss,
            },
            Mouse::MiddleUp => at.map_or(Outcome::Stay, |i| Outcome::Close(self.windows[i])),
            Mouse::RightUp if !self.on_glass(fx, fy) => Outcome::Dismiss,
            _ => Outcome::Stay,
        };
        (outcome, changed)
    }

    /// The pointer left the popup: no card is lit and the peek ends.
    pub fn on_leave(&mut self, gfx: &Gfx) {
        self.set_hover(gfx, None);
        self.peek = None;
    }
}

/// Destroys a half-built popup and its thumbnails when `open` fails part way.
struct Guard(Option<HWND>, Vec<isize>);

impl Drop for Guard {
    fn drop(&mut self) {
        for &t in &self.1 {
            if t != 0 {
                // SAFETY: a thumbnail registered by the failed open, released once.
                let _ = unsafe { DwmUnregisterThumbnail(t) };
            }
        }
        if let Some(h) = self.0 {
            // SAFETY: the window created by the failed open, destroyed once.
            let _ = unsafe { DestroyWindow(h) };
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.peek = None;
        for &t in &self.thumbs {
            if t != 0 {
                // SAFETY: each thumbnail was registered by this preview and is released once.
                let _ = unsafe { DwmUnregisterThumbnail(t) };
            }
        }
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
