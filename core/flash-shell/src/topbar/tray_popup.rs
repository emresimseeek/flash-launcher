//! `DirectComposition` frosted glass System Tray Popover.
//!
//! Pure layout and hit-testing ([`TrayGridLayout`], [`Hit`]) compile and are unit-tested on every
//! OS; on Windows [`TrayPopup`] owns the activating glass popup window anchored beneath the Top
//! Bar `^` chip or above the Dock `^` button.

/// Outer padding in DIPs.
pub const PAD: f32 = 14.0;
/// Columns in the icon grid.
pub const COLS: usize = 5;
/// Tile width and height in DIPs.
pub const TILE: f32 = 36.0;
/// Gap between tiles in DIPs.
pub const GAP: f32 = 6.0;
/// Drawn icon side in DIPs inside each tile (matches native Windows 11 16×16 DIP tray glyphs).
pub const ICON_DRAW: f32 = 16.0;
/// Maximum rows shown without overflowing vertically.
pub const MAX_ROWS: usize = 6;
/// Header row height in DIPs.
pub const HEADER_H: f32 = 26.0;
/// Empty-state height in DIPs.
pub const EMPTY_H: f32 = 54.0;
/// Tooltip footer line height in DIPs.
pub const TIP_H: f32 = 24.0;
/// Vertical gap around the bottom hairline separator in DIPs.
pub const SEP_GAP: f32 = 10.0;
/// Height of the bottom "Open Windows tray" button in DIPs.
pub const BTN_H: f32 = 30.0;
/// Extra vertical clearance in DIPs when anchoring above a bottom Dock `^` button so the
/// magnified tile rim keeps crisp breathing space below the popover.
pub const DOCK_ABOVE_CLEARANCE_DIP: f32 = 10.0;

/// Hit-test target inside the popover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Background / non-interactive area.
    None,
    /// Icon tile at this index in the visible icon list.
    Tile(usize),
    /// The "Open Windows tray" fallback button.
    WindowsTray,
}

/// Pure DIP geometry for a given number of visible tray icons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrayGridLayout {
    /// Total popover width in DIPs.
    pub width: f32,
    /// Total popover height in DIPs.
    pub height: f32,
    /// Inner horizontal span (`width - 2 * PAD`).
    pub inner_w: f32,
    /// Top Y of the icon grid (or empty state) in DIPs.
    pub grid_top: f32,
    /// Height of the icon grid (or empty state) in DIPs.
    pub grid_h: f32,
    /// Number of icons shown (capped at `COLS * MAX_ROWS`).
    pub shown: usize,
    /// Top Y of the 1-line tooltip footer in DIPs (`None` in the empty state).
    pub tip_top: Option<f32>,
    /// Y of the hairline separator in DIPs.
    pub sep_y: f32,
    /// Top Y of the bottom fallback button in DIPs.
    pub btn_top: f32,
}

impl TrayGridLayout {
    /// Computes the popover layout in DIPs for `count` visible tray icons.
    #[must_use]
    pub fn compute(count: usize) -> Self {
        let cols_f = crate::units::fz(COLS);
        let inner_w = cols_f * TILE + (cols_f - 1.0) * GAP;
        let width = inner_w + PAD * 2.0;
        let shown = count.min(COLS * MAX_ROWS);
        let grid_top = PAD + HEADER_H + 6.0;
        let grid_h = if shown == 0 {
            EMPTY_H
        } else {
            let rows = shown.div_ceil(COLS);
            let rows_f = crate::units::fz(rows);
            rows_f * TILE + (rows_f - 1.0) * GAP
        };
        let (tip_top, sep_y) = if shown == 0 {
            (None, grid_top + grid_h + SEP_GAP * 0.5)
        } else {
            let tip = grid_top + grid_h + 6.0;
            (Some(tip), tip + TIP_H + SEP_GAP * 0.5)
        };
        let btn_top = sep_y + SEP_GAP * 0.5;
        let height = btn_top + BTN_H + PAD;
        Self {
            width,
            height,
            inner_w,
            grid_top,
            grid_h,
            shown,
            tip_top,
            sep_y,
            btn_top,
        }
    }

    /// Tile rectangle `(left, top, right, bottom)` in DIPs for `index < self.shown`.
    #[must_use]
    pub fn tile_rect(&self, index: usize) -> Option<(f32, f32, f32, f32)> {
        if index >= self.shown {
            return None;
        }
        let col = index % COLS;
        let row = index / COLS;
        let left = PAD + crate::units::fz(col) * (TILE + GAP);
        let top = self.grid_top + crate::units::fz(row) * (TILE + GAP);
        Some((left, top, left + TILE, top + TILE))
    }

    /// Bottom fallback button rectangle `(left, top, right, bottom)` in DIPs.
    #[must_use]
    pub fn button_rect(&self) -> (f32, f32, f32, f32) {
        (PAD, self.btn_top, PAD + self.inner_w, self.btn_top + BTN_H)
    }

    /// Hit-tests a DIP coordinate inside the popover.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        let (bl, bt, br, bb) = self.button_rect();
        if x >= bl && x <= br && y >= bt && y <= bb {
            return Hit::WindowsTray;
        }
        for i in 0..self.shown {
            if let Some((l, t, r, b)) = self.tile_rect(i)
                && x >= l
                && x <= r
                && y >= t
                && y <= b
            {
                return Hit::Tile(i);
            }
        }
        Hit::None
    }
}

/// Computes the clamped top-left pixel origin `(x, y)` of the popover inside `work`
/// `(left, top, right, bottom)`.
#[must_use]
pub fn popover_origin(
    anchor: (i32, i32),
    size: (i32, i32),
    work: (i32, i32, i32, i32),
    scale: f32,
    above: bool,
) -> (i32, i32) {
    let (ax, ay) = anchor;
    let (width, height) = size;
    let (left, top, right, bottom) = work;
    let x = (ax - width / 2).clamp(left + 6, (right - width - 6).max(left + 6));
    let raw_y = if above {
        ay - height - crate::units::px(DOCK_ABOVE_CLEARANCE_DIP * scale)
    } else {
        ay
    };
    let y = raw_y.clamp(top + 6, (bottom - height - 6).max(top + 6));
    (x, y)
}

#[cfg(windows)]
pub use win::{TrayAnchor, TrayOutcome, TrayPopup};

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{E_FAIL, HWND, POINT, RECT};
    use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    };
    use windows::Win32::Graphics::DirectComposition::{
        IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, GetCursorPos, HWND_NOTOPMOST, HWND_TOPMOST, KillTimer, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow, SetTimer,
        SetWindowPos, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };
    use windows::core::Result;

    use super::{Hit, ICON_DRAW, PAD, TrayGridLayout};
    use crate::dock::view::prepare;
    use crate::gfx::{self, Gfx};
    use crate::glass::engine::{Host, Layer, Pane};
    use crate::glass::math::Fill;
    use crate::ink::{self, Font, REGULAR, SEMIBOLD, of, rect};
    use crate::theme;
    use crate::tray::dispatch::ClickKind;
    use crate::tray::model::TrayIconData;
    use crate::ui::{self, ACTIVATES, Mouse};
    use crate::units::{self, size};

    const TIMER_DBLCLICK: usize = 0x79;
    const DBLCLICK_WAIT_MS: u32 = 220;

    /// Where the Glass Tray Popover anchors on screen.
    #[derive(Debug, Clone, Copy)]
    pub struct TrayAnchor {
        /// Anchor horizontal center in screen pixels.
        pub x: i32,
        /// Anchor edge Y in screen pixels (bottom of top bar when `!above`, top of dock when `above`).
        pub y: i32,
        /// Clamping bounds in screen pixels.
        pub work: RECT,
        /// Monitor scale factor.
        pub scale: f32,
        /// Open above `y` (from the dock) rather than below `y` (from the top bar).
        pub above: bool,
    }

    /// Action emitted by [`TrayPopup`] to its owner ([`crate::root::Root`]).
    #[derive(Debug, Clone)]
    pub enum TrayOutcome {
        /// Stay open.
        Stay,
        /// Dispatch this click to the tray icon's owning window (left/double-click closes the
        /// popover; right-click keeps it open behind the app's native context menu).
        Click(TrayIconData, ClickKind, (i32, i32)),
        /// Close the popover and enter crash-safe native Windows taskbar peek.
        OpenWindowsTray,
    }

    /// Open Glass System Tray Popover window.
    pub struct TrayPopup {
        /// Its window handle.
        pub hwnd: HWND,
        icons: Vec<TrayIconData>,
        layout: TrayGridLayout,
        anchor: TrayAnchor,
        dark: bool,
        fill: Fill,
        hover: Hit,
        pending_click: Option<(usize, (i32, i32))>,
        topmost: bool,
        _layer: Layer,
        pane: Pane,
        _target: IDCompositionTarget,
        root: IDCompositionVisual2,
        surface: IDCompositionSurface,
        size: (u32, u32),
    }

    impl TrayPopup {
        /// Opens the frosted glass tray popover at `anchor`.
        pub fn open(
            gfx: &Gfx,
            host: &Host,
            icons: Vec<TrayIconData>,
            anchor: TrayAnchor,
            (dark, fill): (bool, Fill),
        ) -> Result<Self> {
            let layout = TrayGridLayout::compute(icons.len());
            let k = anchor.scale;
            let (w, h) = (size(layout.width * k), size(layout.height * k));
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
            let hwnd = ui::create_window(ex, WS_POPUP, None, ACTIVATES)
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            prepare(hwnd);
            let layer = host.layer(hwnd)?;
            let mut pane = Pane::new(host, &layer)?;
            let radius = (12.0 * k).round();
            pane.set_style(host, fill, k, radius)?;
            pane.set_rect(0.0, 0.0, units::fu(w), units::fu(h))?;
            // SAFETY: DirectComposition target/visual/surface for our own popup window.
            let (target, root, surface) = unsafe {
                let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
                let root = gfx.dcomp.CreateVisual()?;
                target.SetRoot(&root)?;
                let surface = gfx.surface(w, h)?;
                root.SetContent(&surface)?;
                (target, root, surface)
            };
            let popup = Self {
                hwnd,
                icons,
                layout,
                anchor,
                dark,
                fill,
                hover: Hit::None,
                pending_click: None,
                topmost: true,
                _layer: layer,
                pane,
                _target: target,
                root,
                surface,
                size: (w, h),
            };
            popup.render(gfx)?;
            popup.place(true);
            Ok(popup)
        }

        /// Replaces the live icon list while the popover is open, resizing cleanly if rows changed.
        pub fn update_icons(&mut self, gfx: &Gfx, host: &Host, icons: Vec<TrayIconData>) {
            if icons == self.icons {
                return;
            }
            let next_layout = TrayGridLayout::compute(icons.len());
            let k = self.anchor.scale;
            let next_size = (size(next_layout.width * k), size(next_layout.height * k));
            self.icons = icons;
            self.layout = next_layout;
            if let Hit::Tile(i) = self.hover
                && i >= self.layout.shown
            {
                self.hover = Hit::None;
            }
            if next_size != self.size
                && let Ok(surface) = gfx.surface(next_size.0, next_size.1)
            {
                // SAFETY: swapping our own visual's content surface on the UI thread.
                let _ = unsafe { self.root.SetContent(&surface) };
                self.surface = surface;
                self.size = next_size;
                let radius = (12.0 * k).round();
                let _ = self.pane.set_style(host, self.fill, k, radius);
                let _ =
                    self.pane
                        .set_rect(0.0, 0.0, units::fu(next_size.0), units::fu(next_size.1));
                self.place(false);
            }
            let _ = self.render(gfx);
        }

        /// Lowers or restores the popover's topmost Z-order without moving or activating it.
        pub fn set_topmost(&mut self, topmost: bool) {
            if self.topmost == topmost {
                return;
            }
            self.topmost = topmost;
            let z = if topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            // SAFETY: updating our own popup window's Z-order band without moving or activating it.
            let _ = unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(z),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }

        fn place(&self, activate: bool) {
            let (wi, hi) = (
                i32::try_from(self.size.0).unwrap_or(0),
                i32::try_from(self.size.1).unwrap_or(0),
            );
            let w = self.anchor.work;
            let (x, y) = super::popover_origin(
                (self.anchor.x, self.anchor.y),
                (wi, hi),
                (w.left, w.top, w.right, w.bottom),
                self.anchor.scale,
                self.anchor.above,
            );
            let (insert_after, flags) = if activate {
                let z = if self.topmost {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                (Some(z), SWP_SHOWWINDOW)
            } else {
                (None, SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER)
            };
            // SAFETY: positioning and showing our own popup window without raising above an open menu.
            unsafe {
                let _ = SetWindowPos(self.hwnd, insert_after, x, y, wi, hi, flags);
                if activate {
                    let _ = SetForegroundWindow(self.hwnd);
                }
            }
        }

        /// Handles pointer input in client pixels.
        pub fn on_mouse(&mut self, gfx: &Gfx, kind: Mouse, x: i32, y: i32) -> TrayOutcome {
            let k = self.anchor.scale.max(0.5);
            let hit = self.layout.hit(units::f(x) / k, units::f(y) / k);
            if hit != self.hover {
                self.hover = hit;
                let _ = self.render(gfx);
            }
            match (kind, hit) {
                (Mouse::RightUp, Hit::Tile(i)) => {
                    self.cancel_pending();
                    if let Some(icon) = self.icons.get(i).cloned() {
                        return TrayOutcome::Click(icon, ClickKind::RightClick, cursor_screen());
                    }
                }
                (Mouse::LeftUp, Hit::WindowsTray) => {
                    self.cancel_pending();
                    return TrayOutcome::OpenWindowsTray;
                }
                (Mouse::LeftUp, Hit::Tile(i)) => {
                    if let Some((prev, _)) = self.pending_click
                        && prev == i
                    {
                        self.cancel_pending();
                        if let Some(icon) = self.icons.get(i).cloned() {
                            return TrayOutcome::Click(
                                icon,
                                ClickKind::DoubleClick,
                                cursor_screen(),
                            );
                        }
                    } else {
                        self.cancel_pending();
                        self.pending_click = Some((i, cursor_screen()));
                        // SAFETY: arming a one-shot timer on our own window.
                        let _ = unsafe {
                            SetTimer(Some(self.hwnd), TIMER_DBLCLICK, DBLCLICK_WAIT_MS, None)
                        };
                    }
                }
                _ => {}
            }
            TrayOutcome::Stay
        }

        /// Clears hover when the pointer leaves the popover.
        pub fn on_leave(&mut self, gfx: &Gfx) {
            if self.hover != Hit::None {
                self.hover = Hit::None;
                let _ = self.render(gfx);
            }
        }

        /// Handles our pending single-click timer.
        pub fn on_timer(&mut self, id: usize) -> TrayOutcome {
            if id != TIMER_DBLCLICK {
                return TrayOutcome::Stay;
            }
            // SAFETY: stopping our own one-shot timer.
            let _ = unsafe { KillTimer(Some(self.hwnd), TIMER_DBLCLICK) };
            if let Some((i, pos)) = self.pending_click.take()
                && let Some(icon) = self.icons.get(i).cloned()
            {
                return TrayOutcome::Click(icon, ClickKind::LeftClick, pos);
            }
            TrayOutcome::Stay
        }

        fn cancel_pending(&mut self) {
            if self.pending_click.take().is_some() {
                // SAFETY: cancelling a pending timer on our own window.
                let _ = unsafe { KillTimer(Some(self.hwnd), TIMER_DBLCLICK) };
            }
        }

        #[expect(
            clippy::too_many_lines,
            clippy::many_single_char_names,
            reason = "complete popover frame drawn cleanly in one Direct2D pass with corner coordinates"
        )]
        fn render(&self, gfx: &Gfx) -> Result<()> {
            let k = self.anchor.scale;
            let p = theme::palette(self.dark);
            let ink_c = |a: f32| of(p.text, a);
            let (w, h) = self.size;
            let width = units::fu(w);
            let height = units::fu(h);
            let x = PAD * k;
            let inner = self.layout.inner_w * k;

            gfx::draw(&self.surface, w, h, |dc| {
                // Header: "System tray" + live item count pill.
                let title_font = Font {
                    size: 13.5 * k,
                    weight: SEMIBOLD,
                    tabular: false,
                };
                let title = ink::label(gfx, "System tray", title_font, inner * 0.75)?;
                let header_mid = PAD * k + super::HEADER_H * k * 0.5;
                ink::text(dc, &title, x, header_mid - title.height * 0.5, ink_c(0.96))?;

                let count_text = self.icons.len().to_string();
                let count_font = Font {
                    size: 11.5 * k,
                    weight: SEMIBOLD,
                    tabular: true,
                };
                let count_lbl = ink::label(gfx, &count_text, count_font, 48.0 * k)?;
                let pill_w = (count_lbl.width + 14.0 * k).max(24.0 * k);
                let pill_h = 19.0 * k;
                let pill_l = x + inner - pill_w;
                let pill_t = header_mid - pill_h * 0.5;
                let pill_bg = if self.dark {
                    of(p.sheen, 0.10)
                } else {
                    of(p.text, 0.07)
                };
                ink::fill(
                    dc,
                    rect(pill_l, pill_t, pill_l + pill_w, pill_t + pill_h),
                    pill_h * 0.5,
                    pill_bg,
                )?;
                ink::text(
                    dc,
                    &count_lbl,
                    pill_l + (pill_w - count_lbl.width) * 0.5,
                    pill_t + (pill_h - count_lbl.height) * 0.5,
                    of(p.text_secondary, 0.92),
                )?;

                // Icon grid or empty state.
                if self.layout.shown == 0 {
                    let note_font = Font {
                        size: 12.0 * k,
                        weight: REGULAR,
                        tabular: false,
                    };
                    let note = ink::label(gfx, "No background apps yet", note_font, inner)?;
                    let cy = (self.layout.grid_top + self.layout.grid_h * 0.5) * k;
                    ink::text(
                        dc,
                        &note,
                        x + (inner - note.width) * 0.5,
                        cy - note.height * 0.5,
                        of(p.text_secondary, 0.65),
                    )?;
                } else {
                    let hover_bg = if self.dark {
                        of(p.sheen, 0.13)
                    } else {
                        of(p.text, 0.08)
                    };
                    for i in 0..self.layout.shown {
                        let Some((l, t, r, b)) = self.layout.tile_rect(i) else {
                            continue;
                        };
                        let (tl, tt, tr, tb) = (l * k, t * k, r * k, b * k);
                        if self.hover == Hit::Tile(i) {
                            ink::fill(dc, rect(tl, tt, tr, tb), 8.0 * k, hover_bg)?;
                        }
                        let icon = &self.icons[i];
                        let side = (ICON_DRAW * k).round().max(1.0);
                        let ix = (tl + (tr - tl - side) * 0.5).round();
                        let iy = (tt + (tb - tt - side) * 0.5).round();
                        if let Some(bmp) = &icon.icon
                            && bmp.width > 0
                            && bmp.height > 0
                            && bmp.pixels.len() >= (bmp.width * bmp.height * 4) as usize
                            && let Ok(d2d_bmp) =
                                gfx::bitmap(dc, bmp.width, bmp.height, &bmp.pixels, bmp.width * 4)
                        {
                            let (dw, dh) = match bmp.width.cmp(&bmp.height) {
                                std::cmp::Ordering::Equal => (side, side),
                                std::cmp::Ordering::Greater => (
                                    side,
                                    (side * units::fu(bmp.height) / units::fu(bmp.width))
                                        .round()
                                        .max(1.0),
                                ),
                                std::cmp::Ordering::Less => (
                                    (side * units::fu(bmp.width) / units::fu(bmp.height))
                                        .round()
                                        .max(1.0),
                                    side,
                                ),
                            };
                            let dx = (tl + (tr - tl - dw) * 0.5).round();
                            let dy = (tt + (tb - tt - dh) * 0.5).round();
                            let dst = D2D_RECT_F {
                                left: dx,
                                top: dy,
                                right: dx + dw,
                                bottom: dy + dh,
                            };
                            let exact_1to1 =
                                bmp.width == units::size(dw) && bmp.height == units::size(dh);
                            let interp = if exact_1to1 {
                                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                            } else {
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
                            };
                            // SAFETY: drawing a live bitmap created on `dc` inside BeginDraw/EndDraw.
                            unsafe {
                                dc.DrawBitmap(
                                    &d2d_bmp,
                                    Some(&raw const dst),
                                    1.0,
                                    interp,
                                    None,
                                    None,
                                );
                            }
                        } else {
                            // Clean monogram fallback when an icon bitmap could not be decoded.
                            ink::fill(
                                dc,
                                rect(ix, iy, ix + side, iy + side),
                                5.0 * k,
                                of(p.control, 0.9),
                            )?;
                            let ch = icon
                                .single_line_label()
                                .chars()
                                .find(|c| c.is_alphanumeric())
                                .map_or_else(|| "·".to_owned(), |c| c.to_uppercase().to_string());
                            let mf = Font {
                                size: 11.5 * k,
                                weight: SEMIBOLD,
                                tabular: false,
                            };
                            let ml = ink::label(gfx, &ch, mf, side)?;
                            ink::text(
                                dc,
                                &ml,
                                ix + (side - ml.width) * 0.5,
                                iy + (side - ml.height) * 0.5,
                                ink_c(0.9),
                            )?;
                        }
                    }
                }

                // Live 1-line tooltip footer (omitted in the empty state where there are no icons).
                if let Some(tip_top) = self.layout.tip_top {
                    let tip_y = (tip_top + super::TIP_H * 0.5) * k;
                    let (tip_str, tip_color) = match self.hover {
                        Hit::Tile(i) => {
                            let label = self
                                .icons
                                .get(i)
                                .map(TrayIconData::single_line_label)
                                .filter(|s| !s.is_empty())
                                .unwrap_or("Background app");
                            (label, ink_c(0.88))
                        }
                        _ => ("Right-click for app menu", of(p.text_secondary, 0.62)),
                    };
                    let tip_font = Font {
                        size: 11.5 * k,
                        weight: REGULAR,
                        tabular: false,
                    };
                    let tip_lbl = ink::label(gfx, tip_str, tip_font, inner)?;
                    ink::text(dc, &tip_lbl, x, tip_y - tip_lbl.height * 0.5, tip_color)?;
                }

                // Hairline separator.
                let sep_y = (self.layout.sep_y * k).round() + 0.5;
                ink::line(dc, (x, sep_y), (x + inner, sep_y), 1.0, of(p.divider, 0.9))?;

                // Bottom secondary pill button: "Open Windows tray".
                let (bl, bt, br, bb) = self.layout.button_rect();
                let (bl, bt, br, bb) = (bl * k, bt * k, br * k, bb * k);
                let btn_fill = if self.hover == Hit::WindowsTray {
                    if self.dark {
                        of(p.sheen, 0.14)
                    } else {
                        of(p.text, 0.10)
                    }
                } else {
                    of(p.control, if self.dark { 0.86 } else { 0.92 })
                };
                ink::fill(dc, rect(bl, bt, br, bb), 8.0 * k, btn_fill)?;
                let stroke_b = ink::brush(dc, of(p.stroke, 0.9))?;
                // SAFETY: drawing inside BeginDraw/EndDraw.
                unsafe {
                    dc.DrawRoundedRectangle(
                        &ink::rounded(bl + 0.5, bt + 0.5, br - 0.5, bb - 0.5, 8.0 * k),
                        &stroke_b,
                        1.0,
                        None,
                    );
                }
                let btn_font = Font {
                    size: 12.0 * k,
                    weight: SEMIBOLD,
                    tabular: false,
                };
                let btn_lbl = ink::label(gfx, "Open Windows tray", btn_font, inner - 16.0 * k)?;
                ink::text(
                    dc,
                    &btn_lbl,
                    bl + (br - bl - btn_lbl.width) * 0.5,
                    bt + (bb - bt - btn_lbl.height) * 0.5,
                    ink_c(0.94),
                )?;

                // Outer 1px glass hairline rim matching chips/card.rs.
                let rim = if self.dark {
                    of(p.overlay, 1.0)
                } else {
                    of(p.sheen, 0.7)
                };
                let rim_b = ink::brush(dc, rim)?;
                let r = 12.0 * k;
                // SAFETY: drawing inside BeginDraw/EndDraw.
                unsafe {
                    dc.DrawRoundedRectangle(
                        &ink::rounded(0.5, 0.5, width - 0.5, height - 0.5, r - 0.5),
                        &rim_b,
                        1.0,
                        None,
                    );
                }
                Ok(())
            })?;
            // SAFETY: committing DirectComposition changes on the UI thread.
            unsafe { gfx.dcomp.Commit() }
        }
    }

    impl Drop for TrayPopup {
        fn drop(&mut self) {
            self.cancel_pending();
            // SAFETY: destroying our own popup window once.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }

    fn cursor_screen() -> (i32, i32) {
        let mut pt = POINT::default();
        // SAFETY: `pt` is live for the call.
        let _ = unsafe { GetCursorPos(&raw mut pt) };
        (pt.x, pt.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_grows_by_five_column_rows_and_hits_tiles_and_button() {
        let empty = TrayGridLayout::compute(0);
        assert_eq!(empty.shown, 0);
        assert_eq!(empty.tip_top, None);
        assert_eq!(empty.tile_rect(0), None);
        let expected_empty_h = PAD + HEADER_H + 6.0 + EMPTY_H + SEP_GAP + BTN_H + PAD;
        assert!((empty.height - expected_empty_h).abs() < 1e-4);
        let (bl, bt, br, bb) = empty.button_rect();
        assert_eq!(
            empty.hit(f32::midpoint(bl, br), f32::midpoint(bt, bb)),
            Hit::WindowsTray
        );
        assert_eq!(empty.hit(0.0, 0.0), Hit::None);

        let one_row = TrayGridLayout::compute(5);
        assert!(one_row.tip_top.is_some());
        assert!(one_row.height > empty.height);
        let two_rows = TrayGridLayout::compute(6);
        assert!(two_rows.height > one_row.height);
        let (l, t, r, b) = two_rows.tile_rect(5).expect("6th tile on row 2");
        assert_eq!(
            two_rows.hit(f32::midpoint(l, r), f32::midpoint(t, b)),
            Hit::Tile(5)
        );
        // Gap between tile 0 and tile 1 misses both tiles.
        let (_, t0, r0, b0) = two_rows.tile_rect(0).unwrap();
        assert_eq!(
            two_rows.hit(r0 + GAP * 0.5, f32::midpoint(t0, b0)),
            Hit::None
        );
    }

    #[test]
    fn popover_origin_adds_dock_clearance_when_above() {
        let work = (0, 0, 1920, 1080);
        // Top bar (`above = false`) anchors directly at `anchor.y`.
        assert_eq!(
            popover_origin((1700, 38), (252, 170), work, 1.0, false),
            (1574, 38)
        );
        // Bottom dock (`above = true`) lifts by an extra `DOCK_ABOVE_CLEARANCE_DIP * scale`.
        assert_eq!(
            popover_origin((960, 1010), (252, 170), work, 1.0, true),
            (834, 1010 - 170 - 10)
        );
        assert_eq!(
            popover_origin((960, 1010), (378, 255), work, 1.5, true),
            (771, 1010 - 255 - 15)
        );
        // Clamps to monitor edges.
        assert_eq!(
            popover_origin((1910, 38), (252, 170), work, 1.0, false),
            (1920 - 252 - 6, 38)
        );
    }
}
