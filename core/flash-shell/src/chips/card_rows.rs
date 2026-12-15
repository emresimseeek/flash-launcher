//! The card rows of the top bar's popovers: the live clock heading, a row of pill buttons, the
//! month grid with its paging buttons and a dim note line. Their geometry is shared by drawing and
//! hit testing, so a click always lands on what was drawn.

#![expect(
    clippy::many_single_char_names,
    reason = "drawing code names its corners"
)]

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::core::Result;

use super::calendar::{Month, WEEKDAYS};
use crate::gfx::Gfx;
use crate::ink::{self, Font, REGULAR, SEMIBOLD, of, rect};
use crate::theme::Palette;

/// The month grid's "previous month" button.
pub const MONTH_PREV: u32 = 0xF001;
/// The month grid's "back to this month" button.
pub const MONTH_TODAY: u32 = 0xF002;
/// The month grid's "next month" button.
pub const MONTH_NEXT: u32 = 0xF003;

/// The heading row's height (DIPs).
pub const HERO_H: f32 = 56.0;
/// A button row's height.
pub const BUTTONS_H: f32 = 38.0;
/// A note row's height.
pub const NOTE_H: f32 = 26.0;
const HEAD_H: f32 = 34.0;
const DAYS_H: f32 = 22.0;
const CELL_H: f32 = 28.0;
/// The month grid's height: its header, the weekday names and six weeks.
pub const MONTH_H: f32 = HEAD_H + DAYS_H + CELL_H * 6.0 + 4.0;
const PILL_H: f32 = 26.0;
const GAP: f32 = 6.0;

/// The x span of button `i` of `n` across `inner` pixels starting at `x`.
fn button_span(x: f32, inner: f32, n: usize, i: usize, k: f32) -> (f32, f32) {
    let n_f = crate::units::fu(u32::try_from(n.max(1)).unwrap_or(1));
    let i_f = crate::units::fu(u32::try_from(i).unwrap_or(0));
    let w = (inner - GAP * k * (n_f - 1.0)) / n_f;
    let l = x + i_f * (w + GAP * k);
    (l, l + w)
}

/// The header buttons of the month grid: (id, left, right), right-aligned.
fn month_buttons(x: f32, inner: f32, k: f32) -> [(u32, f32, f32); 3] {
    let (side, today) = (26.0 * k, 52.0 * k);
    let r = x + inner;
    [
        (MONTH_NEXT, r - side, r),
        (MONTH_TODAY, r - side - GAP * k - today, r - side - GAP * k),
        (
            MONTH_PREV,
            r - side * 2.0 - today - GAP * 2.0 * k,
            r - side - today - GAP * 2.0 * k,
        ),
    ]
}

/// Which button of a button row is at `px` (pixels from the card's left).
#[must_use]
pub fn button_hit(ids: &[u32], x: f32, inner: f32, px: f32, k: f32) -> Option<u32> {
    (0..ids.len())
        .find(|&i| {
            let (l, r) = button_span(x, inner, ids.len(), i, k);
            px >= l && px <= r
        })
        .map(|i| ids[i])
}

/// Which paging button of the month grid is at (`px`, `py`); `py` is from the row's top.
#[must_use]
pub fn month_hit(x: f32, inner: f32, px: f32, py: f32, k: f32) -> Option<u32> {
    if py < 0.0 || py > HEAD_H * k {
        return None;
    }
    month_buttons(x, inner, k)
        .into_iter()
        .find(|&(_, l, r)| px >= l && px <= r)
        .map(|b| b.0)
}

/// The live clock and the full date.
pub fn hero(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (x, y, inner, k): (f32, f32, f32, f32),
    (time, date): (&str, &str),
    p: &Palette,
) -> Result<()> {
    let big = Font {
        size: 26.0 * k,
        weight: SEMIBOLD,
        tabular: true,
    };
    let lt = ink::label(gfx, time, big, inner)?;
    ink::text(dc, &lt, x, y, of(p.text, 1.0))?;
    let small = Font {
        size: 12.5 * k,
        weight: REGULAR,
        tabular: false,
    };
    let ld = ink::label(gfx, date, small, inner)?;
    ink::text(
        dc,
        &ld,
        x,
        y + lt.height + 1.0 * k,
        of(p.text_secondary, 0.9),
    )?;
    Ok(())
}

fn pill(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (l, r, mid, k): (f32, f32, f32, f32),
    label: &str,
    primary: bool,
    p: &Palette,
) -> Result<()> {
    let h = PILL_H * k;
    let (back, ink_c) = if primary {
        (of(p.accent, 1.0), of(p.on_accent, 1.0))
    } else {
        (of(p.control, 1.0), of(p.text, 0.95))
    };
    ink::fill(dc, rect(l, mid - h / 2.0, r, mid + h / 2.0), h / 2.0, back)?;
    if !primary {
        stroke_pill(
            dc,
            (l, mid - h / 2.0, r, mid + h / 2.0),
            h / 2.0,
            of(p.stroke, 1.0),
        )?;
    }
    let f = Font {
        size: 12.0 * k,
        weight: SEMIBOLD,
        tabular: true,
    };
    let lb = ink::label(gfx, label, f, (r - l).max(1.0))?;
    ink::text(
        dc,
        &lb,
        (l + r - lb.width) / 2.0,
        mid - lb.height / 2.0,
        ink_c,
    )?;
    Ok(())
}

fn stroke_pill(
    dc: &ID2D1DeviceContext,
    (l, t, r, b): (f32, f32, f32, f32),
    radius: f32,
    c: D2D1_COLOR_F,
) -> Result<()> {
    let brush = ink::brush(dc, c)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.DrawRoundedRectangle(
            &ink::rounded(l + 0.5, t + 0.5, r - 0.5, b - 0.5, radius - 0.5),
            &brush,
            1.0,
            None,
        );
    }
    Ok(())
}

/// A row of pill buttons; the first `primary` of them is drawn in the accent.
pub fn buttons(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (x, y, inner, k): (f32, f32, f32, f32),
    items: &[(u32, String, bool)],
    p: &Palette,
) -> Result<()> {
    let mid = y + BUTTONS_H * k / 2.0;
    for (i, (_, label, primary)) in items.iter().enumerate() {
        let (l, r) = button_span(x, inner, items.len(), i, k);
        pill(gfx, dc, (l, r, mid, k), label, *primary, p)?;
    }
    Ok(())
}

/// A dim line of help text.
pub fn note(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (x, y, inner, k): (f32, f32, f32, f32),
    text: &str,
    p: &Palette,
) -> Result<()> {
    let f = Font {
        size: 12.0 * k,
        weight: REGULAR,
        tabular: false,
    };
    let l = ink::label(gfx, text, f, inner)?;
    ink::text(
        dc,
        &l,
        x,
        y + (NOTE_H * k - l.height) / 2.0,
        of(p.text_secondary, 0.8),
    )?;
    Ok(())
}

/// The month grid: its title and paging buttons, the weekday names and six Monday-first weeks
/// with today in an accent pill.
pub fn month(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (x, y, inner, k): (f32, f32, f32, f32),
    m: &Month,
    p: &Palette,
) -> Result<()> {
    let title = Font {
        size: 14.0 * k,
        weight: SEMIBOLD,
        tabular: false,
    };
    let head_mid = y + HEAD_H * k / 2.0;
    let lt = ink::label(gfx, &m.title(), title, inner * 0.5)?;
    ink::text(
        dc,
        &lt,
        x + 2.0 * k,
        head_mid - lt.height / 2.0,
        of(p.text, 1.0),
    )?;
    let arrow = Font {
        size: 17.0 * k,
        weight: SEMIBOLD,
        tabular: false,
    };
    for (id, l, r) in month_buttons(x, inner, k) {
        let label = match id {
            MONTH_PREV => "‹",
            MONTH_NEXT => "›",
            _ => {
                pill(gfx, dc, (l, r, head_mid, k), "Today", false, p)?;
                continue;
            }
        };
        // The paging arrows are drawn larger than the button text so they read at a glance.
        pill(gfx, dc, (l, r, head_mid, k), "", false, p)?;
        let la = ink::label(gfx, label, arrow, r - l)?;
        ink::text(
            dc,
            &la,
            (l + r - la.width) / 2.0,
            head_mid - la.height / 2.0 - 1.0 * k,
            of(p.text, 0.9),
        )?;
    }
    let cell_w = inner / 7.0;
    let small = Font {
        size: 11.0 * k,
        weight: SEMIBOLD,
        tabular: false,
    };
    let days_top = y + HEAD_H * k;
    for (c, name) in WEEKDAYS.iter().enumerate() {
        let cx = x + cell_w * (crate::units::fu(u32::try_from(c).unwrap_or(0)) + 0.5);
        let l = ink::label(gfx, name, small, cell_w)?;
        ink::text(
            dc,
            &l,
            cx - l.width / 2.0,
            days_top + (DAYS_H * k - l.height) / 2.0,
            of(p.text_secondary, 0.62),
        )?;
    }
    let num = Font {
        size: 12.5 * k,
        weight: REGULAR,
        tabular: true,
    };
    let today_font = Font {
        weight: SEMIBOLD,
        ..num
    };
    let grid_top = days_top + DAYS_H * k;
    for cell in 0..42u8 {
        let Some(day) = m.day_at(cell) else {
            continue;
        };
        let (row, col) = (cell / 7, cell % 7);
        let cx = x + cell_w * (f32::from(col) + 0.5);
        let cy = grid_top + CELL_H * k * (f32::from(row) + 0.5);
        let is_today = m.today == Some(day);
        let weekend = col >= 5;
        let text = day.to_string();
        let l = ink::label(gfx, &text, if is_today { today_font } else { num }, cell_w)?;
        let c = if is_today {
            let side = 24.0 * k;
            ink::fill(
                dc,
                rect(
                    cx - side / 2.0,
                    cy - side / 2.0,
                    cx + side / 2.0,
                    cy + side / 2.0,
                ),
                side / 2.0,
                of(p.accent, 1.0),
            )?;
            of(p.on_accent, 1.0)
        } else if weekend {
            of(p.text_secondary, 0.72)
        } else {
            of(p.text, 0.92)
        };
        ink::text(dc, &l, cx - l.width / 2.0, cy - l.height / 2.0, c)?;
    }
    Ok(())
}
