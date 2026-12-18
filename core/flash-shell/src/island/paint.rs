//! What the island draws over its glass, in window pixels: the compact line of each activity and
//! its expanded card, cross-faded by the morph. Also where the card's buttons are, for input.

#![expect(
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines,
    reason = "drawing code names its corners and lays each card out in one place"
)]

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1,
    ID2D1DeviceContext,
};
use windows::core::Result;

use super::activity::{Activity, Live, Phase, Timer, TimerMode};
use super::geometry::Size;
use crate::chips::model;
use crate::chips::worker::Timeline;
use crate::gfx::Gfx;
use crate::ink::{self, BOLD, Font, Glyph, REGULAR, SEMIBOLD, of, rect};
use crate::theme;

/// A button on an expanded card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Previous track.
    Previous,
    /// Play or pause the track.
    Toggle,
    /// Next track.
    Next,
    /// Pause or resume the timer.
    TimerToggle,
    /// Cancel the timer.
    TimerCancel,
    /// Open Flash Sparks focused on the active thread.
    SparksOpen,
    /// Approve the pending Flash Sparks tool call (`allow_once`).
    SparksApprove,
    /// Deny the pending Flash Sparks tool call.
    SparksDeny,
}

impl Button {
    /// The action Flash.exe carries out.
    #[must_use]
    pub fn action(self) -> &'static str {
        match self {
            Self::Previous => "media_prev",
            Self::Toggle => "media_toggle",
            Self::Next => "media_next",
            Self::TimerToggle => "timer_toggle",
            Self::TimerCancel => "timer_cancel",
            Self::SparksOpen => "sparks_open",
            Self::SparksApprove => "sparks_approve",
            Self::SparksDeny => "sparks_deny",
        }
    }
}

/// The buttons of `live`'s expanded card, as `(button, left, top, side)` in DIPs from the
/// island's top-left corner.
#[must_use]
pub fn buttons(live: Live, size: Size, sparks_has_approval: bool) -> Vec<(Button, f32, f32, f32)> {
    match live {
        Live::Media => {
            let side = 34.0;
            let mid = size.w / 2.0 - side / 2.0;
            let top = size.h - side - 12.0;
            vec![
                (Button::Previous, mid - 58.0, top, side),
                (Button::Toggle, mid, top, side),
                (Button::Next, mid + 58.0, top, side),
            ]
        }
        Live::Timer => {
            let side = 40.0;
            let top = (size.h - side) / 2.0 + 10.0;
            vec![
                (
                    Button::TimerToggle,
                    size.w - 20.0 - side * 2.0 - 10.0,
                    top,
                    side,
                ),
                (Button::TimerCancel, size.w - 20.0 - side, top, side),
            ]
        }
        Live::Sparks => {
            let side = 36.0;
            let top = size.h - side - 14.0;
            if sparks_has_approval {
                vec![
                    (Button::SparksOpen, 20.0, top, side),
                    (
                        Button::SparksApprove,
                        size.w - 20.0 - side * 2.0 - 10.0,
                        top,
                        side,
                    ),
                    (Button::SparksDeny, size.w - 20.0 - side, top, side),
                ]
            } else {
                vec![(Button::SparksOpen, size.w - 20.0 - side, top, side)]
            }
        }
        Live::Idle | Live::Dictation => Vec::new(),
    }
}

/// Everything one frame of the island shows.
pub struct Scene<'a> {
    /// The activity shown.
    pub live: Live,
    /// The data behind it.
    pub activity: &'a Activity,
    /// The island's rectangle in window pixels.
    pub rect: (f32, f32, f32, f32),
    /// The island's size in DIPs (layout units).
    pub size: Size,
    /// Pixels per DIP.
    pub scale: f32,
    /// 0 compact .. 1 expanded.
    pub open: f32,
    /// Seconds since the island started (drives the equalizer and the pulse).
    pub time: f32,
    /// Recent dictation levels, oldest first.
    pub levels: &'a [f32],
    /// The cover art.
    pub art: Option<&'a ID2D1Bitmap1>,
    /// The sheen behind the glass while something runs (see [`super::tone::ambient`]).
    pub tone: Option<theme::Rgb>,
    /// The timer's shown milliseconds now.
    pub timer_ms: u64,
    /// The track's timeline now.
    pub timeline: Option<Timeline>,
    /// The button under the pointer.
    pub hover: Option<Button>,
}

// The island is always Space Black Matte: it sits over any wallpaper at the top of the screen.
fn ink_a(a: f32) -> D2D1_COLOR_F {
    of(theme::TEXT, a)
}

fn accent(a: f32) -> D2D1_COLOR_F {
    of(theme::CHAMPAGNE, a)
}

/// Draws the scene.
pub fn draw(gfx: &Gfx, dc: &ID2D1DeviceContext, s: &Scene) -> Result<()> {
    let (x, y, w, h) = s.rect;
    let clip = ink::rect(x, y, x + w, y + h);
    // SAFETY: drawing on a context inside BeginDraw/EndDraw; the clip is popped below.
    unsafe {
        dc.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    // A faint warm pearl sheen from the top-left while something runs: brushed obsidian catching
    // the light, never a coloured wash.
    if let Some(t) = s.tone {
        let wash = crate::dock::paint::linear(
            dc,
            (x, y),
            (x + w * 0.7, y + h),
            &[(0.0, of(t, theme::GLOW_MAX * 0.75)), (1.0, of(t, 0.0))],
        )?;
        let r = (s.size.h / 2.0).min(24.0) * s.scale;
        // SAFETY: drawing on a context inside BeginDraw/EndDraw.
        unsafe { dc.FillRoundedRectangle(&ink::rounded(x, y, x + w, y + h, r), &wash) };
    }
    let compact = 1.0 - (s.open * 1.6).clamp(0.0, 1.0);
    let open = ((s.open - 0.35) / 0.65).clamp(0.0, 1.0);
    let drawn = if compact > 0.01 {
        compact_line(gfx, dc, s, compact)
    } else {
        Ok(())
    }
    .and_then(|()| {
        if open > 0.01 {
            card(gfx, dc, s, open)
        } else {
            Ok(())
        }
    });
    // SAFETY: pops the clip pushed above.
    unsafe { dc.PopAxisAlignedClip() };
    drawn
}

fn compact_line(gfx: &Gfx, dc: &ID2D1DeviceContext, s: &Scene, a: f32) -> Result<()> {
    let k = s.scale;
    let (x, y, w, h) = s.rect;
    let mid = y + h / 2.0;
    let font = Font {
        size: 12.5 * k,
        weight: SEMIBOLD,
        tabular: true,
    };
    match s.live {
        Live::Idle => {
            let g = 15.0 * k;
            let gap = 6.0 * k;
            let l = ink::label(gfx, "Flash", font, w)?;
            let start = x + ((w - (g + gap + l.width)) / 2.0).round();
            ink::glyph(gfx, dc, Glyph::Bolt, (start, mid - g / 2.0, g), ink_a(a))?;
            ink::text(
                dc,
                &l,
                start + g + gap,
                mid - l.height / 2.0,
                ink_a(0.92 * a),
            )?;
        }
        Live::Media => {
            let side = 22.0 * k;
            art(
                gfx,
                dc,
                s.art,
                (x + 5.0 * k, mid - side / 2.0, side),
                6.0 * k,
                a,
            )?;
            let title = s.activity.media.as_ref().map_or("", |m| m.title.as_str());
            let l = ink::label(gfx, title, font, (w - 80.0 * k).max(10.0))?;
            ink::text(dc, &l, x + 36.0 * k, mid - l.height / 2.0, ink_a(0.95 * a))?;
            equalizer(dc, s, (x + w - 34.0 * k, mid), a)?;
        }
        Live::Timer => {
            let Some(t) = s.activity.timer else {
                return Ok(());
            };
            match progress(t, s.timer_ms) {
                Some(p) => ink::ring(
                    gfx,
                    dc,
                    (x + 16.0 * k, mid),
                    5.5 * k,
                    p,
                    1.8 * k,
                    (ink_a(0.16 * a), accent(a)),
                )?,
                None => ink::dot(dc, x + 16.0 * k, mid, 4.0 * k, accent(a))?,
            }
            let clock = ink::label(gfx, &model::countdown(s.timer_ms), font, w)?;
            ink::text(dc, &clock, x + 28.0 * k, mid - clock.height / 2.0, ink_a(a))?;
            let small = Font {
                size: 11.5 * k,
                weight: REGULAR,
                tabular: false,
            };
            let word = if t.running { t.mode.label() } else { "Paused" };
            let l = ink::label(gfx, word, small, w)?;
            ink::text(
                dc,
                &l,
                x + w - l.width - 16.0 * k,
                mid - l.height / 2.0,
                ink_a(0.7 * a),
            )?;
        }
        Live::Sparks => {
            let Some(sp) = s.activity.sparks.as_ref() else {
                return Ok(());
            };
            let dot_color = if sp.needs_approval() {
                of(theme::DANGER, a)
            } else {
                accent(a)
            };
            ink::dot(dc, x + 16.0 * k, mid, 4.5 * k, dot_color)?;
            let l = ink::label(gfx, &sp.label, font, (w - 42.0 * k).max(10.0))?;
            ink::text(dc, &l, x + 28.0 * k, mid - l.height / 2.0, ink_a(0.95 * a))?;
        }
        Live::Dictation => {
            let pulse = 0.55 + 0.45 * (s.time * 4.0).sin().abs();
            ink::dot(dc, x + 16.0 * k, mid, 4.5 * k, of(theme::DANGER, a * pulse))?;
            let word = match s.activity.dictation.map(|d| d.phase) {
                Some(Phase::Transcribing) => "Transcribing",
                _ => "Listening",
            };
            let l = ink::label(gfx, word, font, w)?;
            ink::text(dc, &l, x + 28.0 * k, mid - l.height / 2.0, ink_a(0.95 * a))?;
            wave(dc, s, (x + w - 74.0 * k, mid, 60.0 * k, 16.0 * k), 9, a)?;
        }
    }
    Ok(())
}

fn card(gfx: &Gfx, dc: &ID2D1DeviceContext, s: &Scene, a: f32) -> Result<()> {
    let k = s.scale;
    let (x, y, w, _) = s.rect;
    let at = |dx: f32, dy: f32| (x + dx * k, y + dy * k);
    let title = Font {
        size: 15.0 * k,
        weight: SEMIBOLD,
        tabular: false,
    };
    let body = Font {
        size: 12.5 * k,
        weight: REGULAR,
        tabular: false,
    };
    match s.live {
        Live::Idle => {
            let g = 18.0 * k;
            let gap = 10.0 * k;
            let l = ink::label(gfx, "Open Flash", title, w)?;
            let start = x + ((w - (g + gap + l.width)) / 2.0).round();
            ink::glyph(
                gfx,
                dc,
                Glyph::Bolt,
                (start, y + (s.size.h * k - g) / 2.0, g),
                ink_a(a),
            )?;
            ink::text(
                dc,
                &l,
                start + g + gap,
                y + (s.size.h * k - l.height) / 2.0,
                ink_a(a),
            )?;
        }
        Live::Media => {
            let m = s.activity.media.clone().unwrap_or_default();
            let (ax, ay) = at(16.0, 16.0);
            art(gfx, dc, s.art, (ax, ay, 72.0 * k), 12.0 * k, a)?;
            let text_w = w - 118.0 * k;
            let t = ink::label(gfx, &m.title, title, text_w)?;
            let (tx, ty) = at(102.0, 18.0);
            ink::text(dc, &t, tx, ty, ink_a(a))?;
            let artist = if m.artist.is_empty() {
                &m.app
            } else {
                &m.artist
            };
            let l = ink::label(gfx, artist, body, text_w)?;
            ink::text(
                dc,
                &l,
                tx,
                ty + t.height + 2.0 * k,
                of(theme::TEXT_SECONDARY, a),
            )?;
            if let Some(lyric) = &m.lyric {
                let small = Font {
                    size: 11.5 * k,
                    weight: REGULAR,
                    tabular: false,
                };
                let l2 = ink::label(gfx, lyric, small, text_w)?;
                ink::text(
                    dc,
                    &l2,
                    tx,
                    ty + 46.0 * k,
                    of(theme::CHAMPAGNE_TEXT, 0.9 * a),
                )?;
            }
            // The progress bar, when the system session knows the timeline.
            let (bx, by) = at(16.0, 98.0);
            let bw = w - 32.0 * k;
            ink::fill(
                dc,
                rect(bx, by, bx + bw, by + 4.0 * k),
                2.0 * k,
                of(theme::STROKE_CONTROL, a),
            )?;
            if let Some(tl) = s.timeline.filter(|t| t.length_ms > 0) {
                let f =
                    crate::units::fu(u32::try_from(tl.position_ms.min(tl.length_ms)).unwrap_or(0))
                        / crate::units::fu(u32::try_from(tl.length_ms).unwrap_or(1).max(1));
                ink::fill(
                    dc,
                    rect(bx, by, bx + bw * f.clamp(0.0, 1.0), by + 4.0 * k),
                    2.0 * k,
                    accent(a),
                )?;
            }
            for (b, l, t, side) in buttons(Live::Media, s.size, false) {
                let glyph = match b {
                    Button::Previous => Glyph::Previous,
                    Button::Next => Glyph::Next,
                    _ if m.playing => Glyph::Pause,
                    _ => Glyph::Play,
                };
                button(gfx, dc, s, (b, l, t, side), glyph, a)?;
            }
        }
        Live::Timer => {
            let Some(t) = s.activity.timer else {
                return Ok(());
            };
            let word = if t.running { t.mode.label() } else { "Paused" };
            let l = ink::label(gfx, word, body, w)?;
            let (lx, ly) = at(20.0, 16.0);
            ink::dot(dc, lx + 4.0 * k, ly + l.height / 2.0, 4.0 * k, accent(a))?;
            ink::text(dc, &l, lx + 14.0 * k, ly, ink_a(0.72 * a))?;
            let big = Font {
                size: 36.0 * k,
                weight: BOLD,
                tabular: true,
            };
            let c = ink::label(gfx, &model::countdown(s.timer_ms), big, w)?;
            let digits_y = ly + 22.0 * k;
            let digits_x = match progress(t, s.timer_ms) {
                Some(p) => {
                    let r = c.height * 0.36;
                    ink::ring(
                        gfx,
                        dc,
                        (lx + r + 1.5 * k, digits_y + c.height / 2.0),
                        r,
                        p,
                        3.0 * k,
                        (ink_a(0.14 * a), accent(a)),
                    )?;
                    lx + r * 2.0 + 14.0 * k
                }
                None => lx,
            };
            ink::text(dc, &c, digits_x, digits_y, ink_a(a))?;
            for (b, l, tt, side) in buttons(Live::Timer, s.size, false) {
                let glyph = match b {
                    Button::TimerCancel => Glyph::Close,
                    _ if t.running => Glyph::Pause,
                    _ => Glyph::Play,
                };
                button(gfx, dc, s, (b, l, tt, side), glyph, a)?;
            }
        }
        Live::Sparks => {
            let Some(sp) = s.activity.sparks.as_ref() else {
                return Ok(());
            };
            let (lx, ly) = at(20.0, 14.0);
            let header = match sp.remote_label.as_deref() {
                Some(remote) => format!("Flash Sparks \u{00B7} {remote}"),
                None => "Flash Sparks".to_owned(),
            };
            let hl = ink::label(gfx, &header, body, (w - 40.0 * k).max(10.0))?;
            ink::dot(
                dc,
                lx + 4.0 * k,
                ly + hl.height / 2.0,
                4.0 * k,
                if sp.needs_approval() {
                    of(theme::DANGER, a)
                } else {
                    accent(a)
                },
            )?;
            ink::text(dc, &hl, lx + 14.0 * k, ly, ink_a(0.72 * a))?;
            let sub = ink::label(gfx, &sp.label, title, (w - 40.0 * k).max(10.0))?;
            ink::text(dc, &sub, lx, ly + hl.height + 6.0 * k, ink_a(a))?;
            for (b, l, tt, side) in buttons(Live::Sparks, s.size, sp.needs_approval()) {
                let glyph = match b {
                    Button::SparksOpen => Glyph::Bolt,
                    Button::SparksApprove => Glyph::Play,
                    Button::SparksDeny => Glyph::Close,
                    _ => Glyph::Bolt,
                };
                button(gfx, dc, s, (b, l, tt, side), glyph, a)?;
            }
        }
        Live::Dictation => {
            let word = match s.activity.dictation.map(|d| d.phase) {
                Some(Phase::Transcribing) => "Transcribing…",
                _ => "Listening…",
            };
            let l = ink::label(gfx, word, title, w)?;
            let (lx, ly) = at(20.0, 14.0);
            let pulse = 0.55 + 0.45 * (s.time * 4.0).sin().abs();
            ink::dot(
                dc,
                lx + 5.0 * k,
                ly + l.height / 2.0,
                5.0 * k,
                of(theme::DANGER, a * pulse),
            )?;
            ink::text(dc, &l, lx + 18.0 * k, ly, ink_a(a))?;
            let (wx, wy) = at(20.0, 62.0);
            wave(dc, s, (wx, wy, w - 40.0 * k, 34.0 * k), 28, a)?;
        }
    }
    Ok(())
}

fn button(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    s: &Scene,
    (b, l, t, side): (Button, f32, f32, f32),
    glyph: Glyph,
    a: f32,
) -> Result<()> {
    let k = s.scale;
    let (x, y, _, _) = s.rect;
    let (bx, by, bs) = (x + l * k, y + t * k, side * k);
    let hot = s.hover == Some(b);
    let main = matches!(
        b,
        Button::Toggle | Button::TimerToggle | Button::SparksApprove
    );
    let back = if main {
        accent(if hot { 1.0 } else { 0.9 } * a)
    } else {
        of(theme::CONTROL, if hot { 1.0 } else { 0.85 } * a)
    };
    ink::dot(dc, bx + bs / 2.0, by + bs / 2.0, bs / 2.0, back)?;
    if !main {
        let rim = ink::brush(dc, of(theme::STROKE_CONTROL, a))?;
        let c = bs / 2.0;
        // SAFETY: drawing on a context inside BeginDraw/EndDraw.
        unsafe {
            dc.DrawEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: windows_numerics::Vector2::new(bx + c, by + c),
                    radiusX: c - 0.5,
                    radiusY: c - 0.5,
                },
                &rim,
                1.0,
                None,
            );
        }
    }
    let g = bs * 0.44;
    let fg = if main {
        of(theme::OBSIDIAN, a)
    } else {
        ink_a(a)
    };
    ink::glyph(
        gfx,
        dc,
        glyph,
        (bx + (bs - g) / 2.0, by + (bs - g) / 2.0, g),
        fg,
    )
}

fn art(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    bitmap: Option<&ID2D1Bitmap1>,
    (x, y, side): (f32, f32, f32),
    radius: f32,
    a: f32,
) -> Result<()> {
    let Some(bmp) = bitmap else {
        // No cover: a matte control tile with a hairline rim and a champagne note.
        ink::fill(
            dc,
            rect(x, y, x + side, y + side),
            radius,
            of(theme::CONTROL, a),
        )?;
        let rim = ink::brush(dc, of(theme::STROKE_CONTROL, a))?;
        // SAFETY: drawing on a context inside BeginDraw/EndDraw.
        unsafe {
            dc.DrawRoundedRectangle(
                &ink::rounded(
                    x + 0.5,
                    y + 0.5,
                    x + side - 0.5,
                    y + side - 0.5,
                    radius - 0.5,
                ),
                &rim,
                1.0,
                None,
            );
        }
        let g = side * 0.46;
        let at = (x + (side - g) / 2.0, y + (side - g) / 2.0, g);
        return ink::glyph(gfx, dc, Glyph::Note, at, accent(a));
    };
    // A rounded cover: the bitmap clipped by a rounded-rectangle layer.
    // SAFETY: drawing on a context inside BeginDraw/EndDraw; the layer is popped below.
    unsafe {
        let shape = ink::rounded(x, y, x + side, y + side, radius);
        let geometry = gfx
            .d2d_factory
            .CreateRoundedRectangleGeometry(&raw const shape)?;
        let params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect(x, y, x + side, y + side),
            geometricMask: std::mem::ManuallyDrop::new(Some(geometry.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: a,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&raw const params, None);
        let dest = rect(x, y, x + side, y + side);
        dc.DrawBitmap(
            bmp,
            Some(&raw const dest),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
        dc.PopLayer();
        std::mem::ManuallyDrop::into_inner(params.geometricMask);
    }
    Ok(())
}

/// Four bars bouncing at their own pace while the track plays, resting low while it is paused.
fn equalizer(dc: &ID2D1DeviceContext, s: &Scene, (x, mid): (f32, f32), a: f32) -> Result<()> {
    let k = s.scale;
    let playing = s.activity.media.as_ref().is_some_and(|m| m.playing);
    for i in 0..4u8 {
        let fi = f32::from(i);
        let level = if playing {
            0.35 + 0.65 * ((s.time * (5.3 + fi * 1.7) + fi * 1.3).sin() * 0.5 + 0.5)
        } else {
            0.25
        };
        let bh = 14.0 * k * level;
        let bx = x + fi * 5.0 * k;
        ink::fill(
            dc,
            rect(bx, mid - bh / 2.0, bx + 3.0 * k, mid + bh / 2.0),
            1.5 * k,
            accent(0.95 * a),
        )?;
    }
    Ok(())
}

/// `count` bars of the latest dictation levels across `(x, mid, w, h)`; transcribing breathes.
fn wave(
    dc: &ID2D1DeviceContext,
    s: &Scene,
    (x, mid, w, h): (f32, f32, f32, f32),
    count: usize,
    a: f32,
) -> Result<()> {
    let k = s.scale;
    let transcribing = s
        .activity
        .dictation
        .is_some_and(|d| d.phase == Phase::Transcribing);
    let step = w / crate::units::fz(count);
    let bar = (step * 0.55).max(1.5 * k);
    for i in 0..count {
        let fi = crate::units::fz(i);
        let level = if transcribing {
            0.3 + 0.25 * ((s.time * 3.0 - fi * 0.45).sin() * 0.5 + 0.5)
        } else {
            let at = s.levels.len().saturating_sub(count) + i;
            s.levels.get(at).copied().unwrap_or(0.0).sqrt().max(0.08)
        };
        let bh = (h * level).max(bar);
        let bx = x + fi * step;
        ink::fill(
            dc,
            rect(bx, mid - bh / 2.0, bx + bar, mid + bh / 2.0),
            bar / 2.0,
            accent((0.55 + 0.45 * level) * a),
        )?;
    }
    Ok(())
}

/// How far a countdown has run (0 at the start, 1 at zero), `None` for a stopwatch or a timer
/// whose length the host did not send.
fn progress(t: Timer, shown_ms: u64) -> Option<f32> {
    let total = t.total_ms.filter(|_| t.mode != TimerMode::Stopwatch)?;
    Some(1.0 - crate::units::share(shown_ms.min(total), total))
}
