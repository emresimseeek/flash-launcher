//! The island's ambient colour: the cover's dominant colour while a track plays, a fixed tone per
//! activity otherwise, always lifted to a colour bright and saturated enough to glow on dark
//! glass. Pure colour math, tested on every OS.

use super::activity::{Live, TimerMode};

/// Focus sessions glow warm.
pub const FOCUS: [u8; 3] = [255, 146, 64];
/// Breaks glow green.
pub const BREAK: [u8; 3] = [76, 217, 140];
/// Plain timers and stopwatches glow blue.
pub const TIMER: [u8; 3] = [86, 156, 255];
/// Dictation glows red, like a recording light.
pub const DICTATION: [u8; 3] = [255, 72, 104];
/// A track without a usable cover glows violet.
pub const MEDIA: [u8; 3] = [170, 120, 255];

/// The ambient colour of `live` (none while idle); `art` is the cover's dominant colour.
#[must_use]
pub fn ambient(live: Live, timer: Option<TimerMode>, art: Option<[u8; 3]>) -> Option<[u8; 3]> {
    let base = match live {
        Live::Idle => return None,
        Live::Media => art.unwrap_or(MEDIA),
        Live::Timer => match timer {
            Some(TimerMode::Focus) => FOCUS,
            Some(TimerMode::Break) => BREAK,
            _ => TIMER,
        },
        Live::Dictation => DICTATION,
    };
    Some(vivid(base))
}

/// `rgb` with its saturation raised to at least 0.45 and its value to 0.8..1, so a muddy cover
/// still gives a glow; greys stay grey-ish (no hue to raise) but brighten.
#[must_use]
pub fn vivid(rgb: [u8; 3]) -> [u8; 3] {
    let (h, s, v) = hsv(rgb);
    let s = if s < 0.08 { s } else { s.max(0.45) };
    rgb_of(h, s, v.clamp(0.8, 1.0))
}

/// The dominant colour of premultiplied BGRA `pixels`: an average weighted towards saturated,
/// opaque pixels, so a grey frame around a colourful cover does not wash it out. `None` for an
/// empty or fully transparent image.
#[must_use]
pub fn dominant(pixels: &[u8]) -> Option<[u8; 3]> {
    let mut sum = [0.0_f64; 3];
    let mut weight = 0.0_f64;
    for &[blue, green, red, alpha] in pixels.as_chunks::<4>().0 {
        let a = f64::from(alpha) / 255.0;
        if a < 0.5 {
            continue;
        }
        let rgb = [red, green, blue].map(|c| (f64::from(c) / a).min(255.0));
        let max = rgb.iter().copied().fold(0.0, f64::max);
        let min = rgb.iter().copied().fold(255.0, f64::min);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        let w = a * (0.05 + sat * sat) * (0.2 + max / 255.0);
        for (s, c) in sum.iter_mut().zip(rgb) {
            *s += c * w;
        }
        weight += w;
    }
    if weight <= 0.0 {
        return None;
    }
    Some(sum.map(|s| channel(s / weight)))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..255 first"
)]
fn channel(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

#[expect(
    clippy::many_single_char_names,
    reason = "the colour model's own names"
)]
fn hsv([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

#[expect(
    clippy::many_single_char_names,
    reason = "the colour model's own names"
)]
fn rgb_of(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|ch| channel(f64::from((ch + m) * 255.0)))
}

#[cfg(test)]
#[path = "tone_tests.rs"]
mod tests;
