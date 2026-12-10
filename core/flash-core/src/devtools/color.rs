//! Hex colour parsing and CSS Color 4 formatting (hex, legacy rgb/rgba, legacy hsl/hsla).

use std::fmt::Write;

/// An 8-bit-per-channel sRGB colour with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    /// Red channel (0..=255).
    pub r: u8,
    /// Green channel (0..=255).
    pub g: u8,
    /// Blue channel (0..=255).
    pub b: u8,
    /// Alpha channel (0..=255; 255 is opaque).
    pub a: u8,
}

impl Rgba8 {
    /// Unpacks a `0xRRGGBBAA` integer.
    #[must_use]
    pub const fn from_u32(rgba: u32) -> Self {
        Self {
            r: ((rgba >> 24) & 0xff) as u8,
            g: ((rgba >> 16) & 0xff) as u8,
            b: ((rgba >> 8) & 0xff) as u8,
            a: (rgba & 0xff) as u8,
        }
    }

    /// Packs into a `0xRRGGBBAA` integer.
    #[must_use]
    pub const fn to_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | (self.a as u32)
    }
}

/// Parses `#rgb`, `#rgba`, `#rrggbb`, or `#rrggbbaa` (case-insensitive, trimmed).
#[must_use]
pub fn parse_hex(input: &str) -> Option<Rgba8> {
    let trimmed = input.trim();
    let hex = trimmed.strip_prefix('#')?;
    let bytes = hex.as_bytes();
    match bytes.len() {
        3 => Some(Rgba8 {
            r: hex_nibble(bytes[0])? * 17,
            g: hex_nibble(bytes[1])? * 17,
            b: hex_nibble(bytes[2])? * 17,
            a: 0xff,
        }),
        4 => Some(Rgba8 {
            r: hex_nibble(bytes[0])? * 17,
            g: hex_nibble(bytes[1])? * 17,
            b: hex_nibble(bytes[2])? * 17,
            a: hex_nibble(bytes[3])? * 17,
        }),
        6 => Some(Rgba8 {
            r: hex_pair(bytes[0], bytes[1])?,
            g: hex_pair(bytes[2], bytes[3])?,
            b: hex_pair(bytes[4], bytes[5])?,
            a: 0xff,
        }),
        8 => Some(Rgba8 {
            r: hex_pair(bytes[0], bytes[1])?,
            g: hex_pair(bytes[2], bytes[3])?,
            b: hex_pair(bytes[4], bytes[5])?,
            a: hex_pair(bytes[6], bytes[7])?,
        }),
        _ => None,
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_pair(hi: u8, lo: u8) -> Option<u8> {
    Some((hex_nibble(hi)? << 4) | hex_nibble(lo)?)
}

/// Writes lower-case `#rrggbb` (when opaque) or `#rrggbbaa` into `out`.
pub fn format_hex(c: Rgba8, out: &mut String) {
    out.clear();
    if c.a == 0xff {
        let _ = write!(out, "#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    } else {
        let _ = write!(out, "#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a);
    }
}

/// Writes the 14-byte swatch icon key `color:rrggbbaa` into `out`.
pub fn format_swatch_key(c: Rgba8, out: &mut String) {
    out.clear();
    let _ = write!(out, "color:{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a);
}

/// Writes legacy CSS `rgb(r, g, b)` or `rgba(r, g, b, a)` into `out`.
pub fn format_rgb(c: Rgba8, out: &mut String) {
    out.clear();
    if c.a == 0xff {
        let _ = write!(out, "rgb({}, {}, {})", c.r, c.g, c.b);
    } else {
        let _ = write!(out, "rgba({}, {}, {}, ", c.r, c.g, c.b);
        format_legacy_alpha(c.a, out);
        out.push(')');
    }
}

/// Writes legacy CSS `hsl(h, s%, l%)` or `hsla(h, s%, l%, a)` into `out`.
pub fn format_hsl(c: Rgba8, out: &mut String) {
    out.clear();
    let (h, s, l) = rgb_to_hsl(c.r, c.g, c.b);
    if c.a == 0xff {
        let _ = write!(out, "hsl({h}, {s}%, {l}%)");
    } else {
        let _ = write!(out, "hsla({h}, {s}%, {l}%, ");
        format_legacy_alpha(c.a, out);
        out.push(')');
    }
}

/// Serializes an 8-bit alpha channel using integer arithmetic for the CSS Color 4 legacy alpha
/// algorithm: first check for an integer percentage `n` in `0..=100` where `round_half_up(n * 2.55) == a`,
/// otherwise fall back to `round_half_up(a / 0.255)` thousandths.
pub fn format_legacy_alpha(a: u8, out: &mut String) {
    if a == 0 {
        out.push('0');
        return;
    }
    if a == 255 {
        out.push('1');
        return;
    }
    let target = u32::from(a);
    for n in 1u32..100 {
        if (255 * n + 50) / 100 == target {
            if n % 10 == 0 {
                let _ = write!(out, "0.{}", n / 10);
            } else {
                let _ = write!(out, "0.{n:02}");
            }
            return;
        }
    }
    // Fallback: round half up to thousandths via exact integer arithmetic.
    let thousandths = (2000 * target + 255) / 510;
    if thousandths % 100 == 0 {
        let _ = write!(out, "0.{}", thousandths / 100);
    } else if thousandths % 10 == 0 {
        let _ = write!(out, "0.{:02}", thousandths / 10);
    } else {
        let _ = write!(out, "0.{thousandths:03}");
    }
}

/// Converts 8-bit sRGB channels to whole-degree hue (`0..360`) and whole-percent saturation and
/// lightness (`0..=100`), rounding halves towards +infinity and writing powerless hues as 0.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "values are clamped to non-negative ranges [0, 360] and [0, 100] before casting"
)]
pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let rf = f64::from(r) / 255.0;
    let gf = f64::from(g) / 255.0;
    let bf = f64::from(b) / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let d = max - min;
    let light = f64::midpoint(min, max);
    let sat = if d == 0.0 {
        0.0
    } else {
        d / (1.0 - (2.0 * light - 1.0).abs())
    };

    let hue = if d == 0.0 || sat <= 1e-12 {
        0.0
    } else if r >= g && r >= b {
        ((gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }) * 60.0
    } else if g >= r && g >= b {
        ((bf - rf) / d + 2.0) * 60.0
    } else {
        ((rf - gf) / d + 4.0) * 60.0
    };

    let l_pct = ((light * 100.0 + 0.5).floor() as u8).min(100);
    let s_pct = ((sat * 100.0 + 0.5).floor() as u8).min(100);
    let h_deg = if s_pct == 0 {
        0
    } else {
        ((hue + 0.5).floor() as u16) % 360
    };
    (h_deg, s_pct, l_pct)
}

#[cfg(test)]
mod tests {
    use super::{
        Rgba8, format_hex, format_hsl, format_legacy_alpha, format_rgb, format_swatch_key,
        parse_hex,
    };

    #[test]
    fn parses_all_valid_hex_forms_and_rejects_invalid() {
        assert_eq!(
            parse_hex("#f80"),
            Some(Rgba8 {
                r: 255,
                g: 136,
                b: 0,
                a: 255
            })
        );
        assert_eq!(
            parse_hex("  #FFF  "),
            Some(Rgba8 {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            })
        );
        assert_eq!(
            parse_hex("#ff88"),
            Some(Rgba8 {
                r: 255,
                g: 255,
                b: 136,
                a: 136
            })
        );
        assert_eq!(
            parse_hex("#3B82f6"),
            Some(Rgba8 {
                r: 59,
                g: 130,
                b: 246,
                a: 255
            })
        );
        assert_eq!(
            parse_hex("#ff880080"),
            Some(Rgba8 {
                r: 255,
                g: 136,
                b: 0,
                a: 128
            })
        );
        for bad in [
            "#12345",
            "#ggg",
            "#ff8800 x",
            "ff8800",
            "#",
            "#12",
            "#123456789",
        ] {
            assert_eq!(parse_hex(bad), None, "should reject {bad}");
        }
    }

    #[test]
    fn formats_hex_rgb_hsl_and_swatch_key() {
        let mut out = String::new();

        let orange = parse_hex("#f80").expect("valid");
        format_hex(orange, &mut out);
        assert_eq!(out, "#ff8800");
        format_rgb(orange, &mut out);
        assert_eq!(out, "rgb(255, 136, 0)");
        format_hsl(orange, &mut out);
        assert_eq!(out, "hsl(32, 100%, 50%)");
        format_swatch_key(orange, &mut out);
        assert_eq!(out, "color:ff8800ff");

        let half = parse_hex("#ff880080").expect("valid");
        format_hex(half, &mut out);
        assert_eq!(out, "#ff880080");
        format_rgb(half, &mut out);
        assert_eq!(out, "rgba(255, 136, 0, 0.5)");
        format_hsl(half, &mut out);
        assert_eq!(out, "hsla(32, 100%, 50%, 0.5)");
        format_swatch_key(half, &mut out);
        assert_eq!(out, "color:ff880080");

        let transparent = parse_hex("#ff880000").expect("valid");
        format_rgb(transparent, &mut out);
        assert_eq!(out, "rgba(255, 136, 0, 0)");

        let gray = parse_hex("#808080").expect("valid");
        format_hsl(gray, &mut out);
        assert_eq!(out, "hsl(0, 0%, 50%)");

        let white = parse_hex("#FFF").expect("valid");
        format_hex(white, &mut out);
        assert_eq!(out, "#ffffff");

        let four = parse_hex("#ff88").expect("valid");
        format_hex(four, &mut out);
        assert_eq!(out, "#ffff8888");
    }

    #[test]
    fn legacy_alpha_takes_the_percent_step_first() {
        let mut out = String::new();
        format_legacy_alpha(0x80, &mut out);
        assert_eq!(out, "0.5");

        out.clear();
        format_legacy_alpha(237, &mut out);
        assert_eq!(out, "0.93");

        out.clear();
        format_legacy_alpha(236, &mut out);
        assert_eq!(out, "0.925");
    }

    #[test]
    fn every_alpha_byte_round_trips_through_decimal_text() {
        let mut out = String::new();
        for a in 0u8..=255 {
            out.clear();
            format_legacy_alpha(a, &mut out);
            let (num, den): (u32, u32) = if out == "0" {
                (0, 1)
            } else if out == "1" {
                (1, 1)
            } else {
                let frac = out.strip_prefix("0.").expect("decimal 0.x");
                let digits: u32 = frac.parse().expect("digits");
                let scale = 10u32.pow(u32::try_from(frac.len()).expect("len"));
                (digits, scale)
            };
            // Round half up: (num * 255 / den) -> (2 * num * 255 + den) / (2 * den).
            let back = (2 * num * 255 + den) / (2 * den);
            assert_eq!(back, u32::from(a), "alpha {a} formatted as {out}");
        }
    }
}
