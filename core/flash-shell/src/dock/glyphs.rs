//! Flash's own art for the shell buttons (Start, File Explorer, Search, Task View, System Tray,
//! Show Desktop) and the customize-mode remove badge: a glass bubble with a crisp line glyph,
//! painted once per size and theme like every other icon.

#![expect(
    clippy::many_single_char_names,
    reason = "drawing code names its corners"
)]

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE, D2D1_STROKE_STYLE_PROPERTIES1, ID2D1DeviceContext,
    ID2D1StrokeStyle,
};
use windows::core::Result;
use windows_numerics::Vector2;

use super::paint::{linear, of, rounded, solid};
use super::shell_buttons::ShellButton;
use crate::theme;

struct Look {
    top: D2D1_COLOR_F,
    bottom: D2D1_COLOR_F,
    rim: D2D1_COLOR_F,
    ink: D2D1_COLOR_F,
}

fn look(dark: bool) -> Look {
    if dark {
        Look {
            top: of(theme::PEARL, 0.10),
            bottom: of(theme::PEARL, 0.03),
            rim: of(theme::PEARL, 0.14),
            ink: of(theme::TEXT, 0.95),
        }
    } else {
        Look {
            top: of(theme::GLINT, 0.78),
            bottom: of(theme::GLINT, 0.46),
            rim: of(theme::INK, 0.10),
            ink: of(theme::INK, 0.92),
        }
    }
}

fn round_caps(dc: &ID2D1DeviceContext) -> Result<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        ..D2D1_STROKE_STYLE_PROPERTIES1::default()
    };
    // SAFETY: plain resource creation through the context's factory.
    unsafe {
        let factory = dc.GetFactory()?;
        let f1: windows::Win32::Graphics::Direct2D::ID2D1Factory1 =
            windows::core::Interface::cast(&factory)?;
        Ok(f1.CreateStrokeStyle(&raw const props, None)?.into())
    }
}

/// A shell button's icon: a rounded glass bubble filling the `size` square at `(x, y)` with the
/// button's glyph centred on it.
#[expect(clippy::too_many_lines, reason = "six small glyphs drawn side by side")]
pub fn shell_button(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    size: f32,
    button: ShellButton,
    dark: bool,
) -> Result<()> {
    let s = size;
    let k = look(dark);
    let body = linear(dc, (x, y), (x, y + s), &[(0.0, k.top), (1.0, k.bottom)])?;
    let rim = solid(dc, k.rim)?;
    let ink = solid(dc, k.ink)?;
    let caps = round_caps(dc)?;
    let line = (s * 0.075).max(1.5);
    let (cx, cy) = (x + s / 2.0, y + s / 2.0);
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        let bubble = rounded(
            x + s * 0.06,
            y + s * 0.06,
            x + s * 0.94,
            y + s * 0.94,
            s * 0.24,
        );
        dc.FillRoundedRectangle(&raw const bubble, &body);
        dc.DrawRoundedRectangle(&raw const bubble, &rim, 1.0, None);
        match button {
            ShellButton::Start => {
                // Four rounded tiles in a square.
                let g = s * 0.36;
                let gap = s * 0.04;
                let t = (g - gap) / 2.0;
                for i in 0..4_u8 {
                    let (dx, dy) = (f32::from(i % 2), f32::from(i / 2));
                    let l = cx - g / 2.0 + dx * (t + gap);
                    let tp = cy - g / 2.0 + dy * (t + gap);
                    dc.FillRoundedRectangle(&rounded(l, tp, l + t, tp + t, t * 0.22), &ink);
                }
            }
            ShellButton::FileExplorer => {
                // A crisp rounded folder with an angled top-left tab and clean interior.
                let (w, h) = (s * 0.42, s * 0.36);
                let (l, tp) = (cx - w / 2.0, cy - h / 2.0);
                let body_top = tp + h * 0.30;
                let r = s * 0.045;
                let tab_x = l + w * 0.36;
                let join_x = l + w * 0.48;
                dc.DrawLine(
                    Vector2::new(l, body_top + r),
                    Vector2::new(l, tp),
                    &ink,
                    line,
                    &caps,
                );
                dc.DrawLine(
                    Vector2::new(l, tp),
                    Vector2::new(tab_x, tp),
                    &ink,
                    line,
                    &caps,
                );
                dc.DrawLine(
                    Vector2::new(tab_x, tp),
                    Vector2::new(join_x, body_top),
                    &ink,
                    line,
                    &caps,
                );
                let folder = rounded(l, body_top, l + w, tp + h, r);
                dc.DrawRoundedRectangle(&raw const folder, &ink, line, None);
            }
            ShellButton::Search => {
                let r = s * 0.15;
                let (lx, ly) = (cx - s * 0.04, cy - s * 0.04);
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2::new(lx, ly),
                        radiusX: r,
                        radiusY: r,
                    },
                    &ink,
                    line,
                    None,
                );
                let d = r * std::f32::consts::FRAC_1_SQRT_2;
                dc.DrawLine(
                    Vector2::new(lx + d * 1.15, ly + d * 1.15),
                    Vector2::new(lx + r * 1.85, ly + r * 1.85),
                    &ink,
                    line * 1.15,
                    &caps,
                );
            }
            ShellButton::TaskView => {
                // A window with a second one peeking out behind it.
                let (w, h) = (s * 0.36, s * 0.27);
                let back = rounded(
                    cx - w / 2.0 + s * 0.07,
                    cy - h / 2.0 - s * 0.07,
                    cx + w / 2.0 + s * 0.07,
                    cy + h / 2.0 - s * 0.07,
                    s * 0.05,
                );
                dc.DrawRoundedRectangle(&raw const back, &ink, line * 0.8, None);
                let front = rounded(
                    cx - w / 2.0 - s * 0.04,
                    cy - h / 2.0 + s * 0.04,
                    cx + w / 2.0 - s * 0.04,
                    cy + h / 2.0 + s * 0.04,
                    s * 0.05,
                );
                dc.FillRoundedRectangle(&raw const front, &body);
                dc.DrawRoundedRectangle(&raw const front, &ink, line, None);
            }
            ShellButton::Tray => {
                // Crisp upward chevron `^` centred inside the bubble.
                let (w, h) = (s * 0.17, s * 0.10);
                dc.DrawLine(
                    Vector2::new(cx - w, cy + h),
                    Vector2::new(cx, cy - h),
                    &ink,
                    line * 1.15,
                    &caps,
                );
                dc.DrawLine(
                    Vector2::new(cx, cy - h),
                    Vector2::new(cx + w, cy + h),
                    &ink,
                    line * 1.15,
                    &caps,
                );
            }
            ShellButton::ShowDesktop => {
                // A screen on a stand.
                let (w, h) = (s * 0.42, s * 0.28);
                let screen = rounded(
                    cx - w / 2.0,
                    cy - h / 2.0 - s * 0.05,
                    cx + w / 2.0,
                    cy + h / 2.0 - s * 0.05,
                    s * 0.04,
                );
                dc.DrawRoundedRectangle(&raw const screen, &ink, line, None);
                let foot = cy + h / 2.0 - s * 0.05;
                dc.DrawLine(
                    Vector2::new(cx, foot),
                    Vector2::new(cx, foot + s * 0.09),
                    &ink,
                    line,
                    &caps,
                );
                dc.DrawLine(
                    Vector2::new(cx - s * 0.1, foot + s * 0.1),
                    Vector2::new(cx + s * 0.1, foot + s * 0.1),
                    &ink,
                    line,
                    &caps,
                );
            }
        }
    }
    Ok(())
}

/// The customize-mode remove badge: a small round glass button with a cross, `d` pixels across.
pub fn badge(dc: &ID2D1DeviceContext, d: f32, dark: bool) -> Result<()> {
    let p = theme::palette(dark);
    let (fill, ink, rim) = (of(p.control, 0.98), of(p.text, 1.0), of(p.overlay, 1.0));
    let body = solid(dc, fill)?;
    let edge = solid(dc, rim)?;
    let pen = solid(dc, ink)?;
    let caps = round_caps(dc)?;
    let r = d / 2.0 - 1.0;
    let c = Vector2::new(d / 2.0, d / 2.0);
    let arm = r * 0.42;
    let width = (d * 0.11).max(1.4);
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        let disc = D2D1_ELLIPSE {
            point: c,
            radiusX: r,
            radiusY: r,
        };
        dc.FillEllipse(&raw const disc, &body);
        dc.DrawEllipse(&raw const disc, &edge, 1.0, None);
        dc.DrawLine(
            Vector2::new(c.X - arm, c.Y - arm),
            Vector2::new(c.X + arm, c.Y + arm),
            &pen,
            width,
            &caps,
        );
        dc.DrawLine(
            Vector2::new(c.X + arm, c.Y - arm),
            Vector2::new(c.X - arm, c.Y + arm),
            &pen,
            width,
            &caps,
        );
    }
    Ok(())
}
