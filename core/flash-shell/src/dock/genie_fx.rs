//! The genie effect on screen (opt-in): before the dock minimizes a window it takes a picture of
//! it (`PrintWindow` with full content), turns the system's own minimize animation off for that
//! window (`DWMWA_TRANSITIONS_FORCEDISABLED`), and plays the warp in a short-lived topmost
//! overlay that Direct2D redraws each frame from the picture's bands ([`super::genie`]).
//! Restoring plays the same picture backwards and shows the window when it lands. Anything that
//! fails (no picture, no surface) falls back to the ordinary minimize and restore.

#![expect(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "pixel and rectangle code names its edges"
)]

use std::time::Instant;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_INTERPOLATION_MODE_LINEAR, ID2D1Bitmap1};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED, DwmGetWindowAttribute,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowRect, HWND_TOPMOST, PW_RENDERFULLCONTENT, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::Result;

use super::config::Edge;
use super::genie::{self, Rect};
use super::view::prepare;
use crate::gfx::{self, Gfx};
use crate::ui;
use crate::units::{f, fu};

/// The largest side of a picture the effect takes (larger windows just minimize).
const MAX_SIDE: i32 = 4096;

/// A window's picture: premultiplied BGRA, opaque, cropped to its visible frame.
pub struct Picture {
    w: u32,
    h: u32,
    pixels: Vec<u8>,
    /// Where it sat on screen.
    pub at: Rect,
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

fn frame(window: HWND) -> Option<(RECT, RECT)> {
    let mut outer = RECT::default();
    let mut visible = RECT::default();
    // SAFETY: rect reads into locals; a stale handle fails.
    unsafe {
        GetWindowRect(window, &raw mut outer).ok()?;
        if DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut visible).cast(),
            u32::try_from(size_of::<RECT>()).unwrap_or(16),
        )
        .is_err()
        {
            visible = outer;
        }
    }
    Some((outer, visible))
}

/// Takes `window`'s picture; `None` when it is too large, empty or the system refuses. Blocks for
/// as long as the window takes to draw itself (a few milliseconds for a responsive window).
#[must_use]
pub fn picture(window: isize) -> Option<Picture> {
    let h = hwnd(window);
    let (outer, visible) = frame(h)?;
    let (ow, oh) = (outer.right - outer.left, outer.bottom - outer.top);
    if ow <= 0 || oh <= 0 || ow > MAX_SIDE || oh > MAX_SIDE {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: ow,
            biHeight: -oh,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let (uw, uh) = (u32::try_from(ow).ok()?, u32::try_from(oh).ok()?);
    let mut full = vec![0u8; (uw as usize) * (uh as usize) * 4];
    // SAFETY: a memory DC and DIB section of our own, selected, printed into, copied out of and
    // released in reverse order on every path; `bits` points at `ow * oh * 4` bytes while the
    // section lives.
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let section = CreateDIBSection(
            Some(dc),
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            None,
            0,
        );
        let ok = match section {
            Ok(section) if !bits.is_null() => {
                let old = SelectObject(dc, HGDIOBJ(section.0));
                let printed =
                    PrintWindow(h, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
                if printed {
                    std::ptr::copy_nonoverlapping(bits.cast::<u8>(), full.as_mut_ptr(), full.len());
                }
                SelectObject(dc, old);
                let _ = DeleteObject(HGDIOBJ(section.0));
                printed
            }
            _ => false,
        };
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if !ok {
            return None;
        }
    }
    // Crop away the invisible resize borders and make it opaque (GDI leaves alpha undefined).
    let (cl, ct) = (visible.left - outer.left, visible.top - outer.top);
    let (cw, ch) = (visible.right - visible.left, visible.bottom - visible.top);
    if cl < 0 || ct < 0 || cw <= 0 || ch <= 0 || cl + cw > ow || ct + ch > oh {
        return None;
    }
    let (cw_u, ch_u) = (usize::try_from(cw).ok()?, usize::try_from(ch).ok()?);
    let (cl_u, ct_u, ow_u) = (
        usize::try_from(cl).ok()?,
        usize::try_from(ct).ok()?,
        usize::try_from(ow).ok()?,
    );
    let mut pixels = Vec::with_capacity(cw_u * ch_u * 4);
    for row in 0..ch_u {
        let start = ((ct_u + row) * ow_u + cl_u) * 4;
        let line = full.get(start..start + cw_u * 4)?;
        pixels.extend(
            line.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255]),
        );
    }
    Some(Picture {
        w: u32::try_from(cw).ok()?,
        h: u32::try_from(ch).ok()?,
        pixels,
        at: Rect {
            left: f(visible.left),
            top: f(visible.top),
            right: f(visible.right),
            bottom: f(visible.bottom),
        },
    })
}

/// Turns the system's minimize and restore animation of `window` off (`true`) or back on.
pub fn system_transitions_off(window: isize, off: bool) {
    let value: i32 = i32::from(off);
    // SAFETY: a BOOL-sized attribute of a window; failure leaves the default.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd(window),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const value).cast(),
            4,
        )
    };
}

/// One running effect.
pub struct Run {
    hwnd: HWND,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual2,
    surface: IDCompositionSurface,
    bitmap: ID2D1Bitmap1,
    size: (u32, u32),
    origin: (f32, f32),
    picture: (f32, f32),
    from: Rect,
    icon: Rect,
    edge: Edge,
    started: Instant,
    /// True for minimize (into the icon), false for restore (out of it).
    pub minimize: bool,
    /// The window it is for.
    pub window: isize,
}

impl Run {
    /// Opens the overlay over `pic`'s place and `icon` and draws the first frame.
    pub fn start(
        gfx: &Gfx,
        pic: &Picture,
        icon: Rect,
        edge: Edge,
        window: isize,
        minimize: bool,
    ) -> Result<Self> {
        let fail = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
        let l = pic.at.left.min(icon.left).floor();
        let t = pic.at.top.min(icon.top).floor();
        let r = pic.at.right.max(icon.right).ceil();
        let b = pic.at.bottom.max(icon.bottom).ceil();
        let (w, h) = (crate::units::size(r - l), crate::units::size(b - t));
        if w == 0 || h == 0 {
            return Err(fail());
        }
        let overlay = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT,
            WS_POPUP,
            None,
            0,
        )
        .ok_or_else(fail)?;
        prepare(overlay);
        let built = (|| -> Result<Self> {
            let ctx = gfx.context()?;
            let bitmap = gfx::bitmap(&ctx, pic.w, pic.h, &pic.pixels, pic.w * 4)?;
            // SAFETY: a topmost composition target and one visual for our own window.
            let (target, visual, surface) = unsafe {
                let target = gfx.dcomp.CreateTargetForHwnd(overlay, true)?;
                let visual = gfx.dcomp.CreateVisual()?;
                let surface = gfx.surface(w, h)?;
                visual.SetContent(&surface)?;
                target.SetRoot(&visual)?;
                (target, visual, surface)
            };
            Ok(Self {
                hwnd: overlay,
                _target: target,
                _visual: visual,
                surface,
                bitmap,
                size: (w, h),
                origin: (l, t),
                picture: (fu(pic.w), fu(pic.h)),
                from: pic.at,
                icon,
                edge,
                started: Instant::now(),
                minimize,
                window,
            })
        })();
        let mut run = match built {
            Ok(run) => run,
            Err(e) => {
                // SAFETY: destroying the overlay we just created.
                let _ = unsafe { DestroyWindow(overlay) };
                return Err(e);
            }
        };
        run.draw(if minimize { 0.0 } else { 1.0 })?;
        // SAFETY: showing our own overlay without activating it, then committing its first frame.
        unsafe {
            SetWindowPos(
                overlay,
                Some(HWND_TOPMOST),
                crate::units::px(l),
                crate::units::px(t),
                i32::try_from(w).unwrap_or(i32::MAX),
                i32::try_from(h).unwrap_or(i32::MAX),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            gfx.dcomp.Commit()?;
        }
        run.started = Instant::now();
        Ok(run)
    }

    fn draw(&mut self, progress: f32) -> Result<()> {
        let bands = genie::bands(self.from, self.icon, self.edge, progress, genie::BANDS);
        let alpha = genie::opacity(progress);
        let (ox, oy) = self.origin;
        let (pw, ph) = self.picture;
        let bitmap = self.bitmap.clone();
        let vertical = self.edge.horizontal();
        gfx::draw(&self.surface, self.size.0, self.size.1, |dc| {
            for b in &bands {
                let src = if vertical {
                    D2D_RECT_F {
                        left: 0.0,
                        right: pw,
                        top: b.from * ph,
                        bottom: b.to * ph,
                    }
                } else if self.edge == Edge::Left {
                    // Travel runs right to left: the slice nearest the dock is the left one.
                    D2D_RECT_F {
                        left: (1.0 - b.to) * pw,
                        right: (1.0 - b.from) * pw,
                        top: 0.0,
                        bottom: ph,
                    }
                } else {
                    D2D_RECT_F {
                        left: b.from * pw,
                        right: b.to * pw,
                        top: 0.0,
                        bottom: ph,
                    }
                };
                let dst = D2D_RECT_F {
                    left: b.dst.left - ox,
                    top: b.dst.top - oy,
                    right: b.dst.right - ox,
                    bottom: b.dst.bottom - oy,
                };
                // SAFETY: drawing on a context inside BeginDraw/EndDraw.
                unsafe {
                    dc.DrawBitmap(
                        &bitmap,
                        Some(&raw const dst),
                        alpha,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        Some(&raw const src),
                        None,
                    );
                }
            }
            Ok(())
        })
    }

    /// Draws the frame for `now` (the caller commits); false once it has finished.
    pub fn step(&mut self, now: Instant) -> bool {
        let t = now.saturating_duration_since(self.started).as_secs_f32() / genie::SECONDS;
        if t >= 1.0 {
            return false;
        }
        let eased = t * t * (3.0 - 2.0 * t);
        let p = if self.minimize { eased } else { 1.0 - eased };
        self.draw(p).is_ok()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // SAFETY: destroying our own overlay once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
