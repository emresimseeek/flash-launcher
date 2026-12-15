//! Number conversions between window pixels (integers) and drawing coordinates (floats). Screen
//! coordinates stay far below 2^24, where `f32` is exact, so these casts lose nothing in practice;
//! keeping them here keeps the rest of the crate free of scattered cast lints.

/// An integer pixel coordinate as a drawing coordinate.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "screen coordinates are far below 2^24"
)]
pub fn f(value: i32) -> f32 {
    value as f32
}

/// An unsigned size as a drawing coordinate.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "surface sizes are far below 2^24"
)]
pub fn fu(value: u32) -> f32 {
    value as f32
}

/// A count as a drawing coordinate.
#[must_use]
#[expect(clippy::cast_precision_loss, reason = "item counts are tiny")]
pub fn fz(value: usize) -> f32 {
    value as f32
}

/// A drawing coordinate rounded to the nearest pixel; non-finite values become 0.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped into the i32 range first"
)]
pub fn px(value: f32) -> i32 {
    if value.is_finite() {
        value.round().clamp(-1.0e9, 1.0e9) as i32
    } else {
        0
    }
}

/// A drawing size rounded up to whole pixels, at least 1.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 1..=1e6 first"
)]
pub fn size(value: f32) -> u32 {
    if value.is_finite() {
        value.ceil().clamp(1.0, 1.0e6) as u32
    } else {
        1
    }
}

/// A 0..1 fraction as a colour channel byte.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0..=255 first"
)]
pub fn byte(fraction: f32) -> u8 {
    if fraction.is_finite() {
        (fraction * 255.0).round().clamp(0.0, 255.0) as u8
    } else {
        0
    }
}

/// A DPI as a scale factor (96 = 1.0); anything unusable is 1.0.
#[must_use]
pub fn scale(dpi: u32) -> f32 {
    if dpi == 0 { 1.0 } else { fu(dpi) / 96.0 }
}

/// A channel value in 0..255 (as a float) rounded to a byte; non-finite values become 0.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0..=255 first"
)]
pub fn to_u8(value: f32) -> u8 {
    if value.is_finite() {
        value.round().clamp(0.0, 255.0) as u8
    } else {
        0
    }
}

/// A non-negative pixel coordinate truncated to its column or row; negative or non-finite is 0.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped into 0..=1e6 first"
)]
pub fn to_u32(value: f32) -> u32 {
    if value.is_finite() {
        value.floor().clamp(0.0, 1.0e6) as u32
    } else {
        0
    }
}

/// `part / whole` as a share (0 when `whole` is 0).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "pixel counts of an icon are far below 2^24"
)]
pub fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        part as f32 / whole as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_round_and_clamp() {
        assert_eq!(px(2.5), 3);
        assert_eq!(px(-2.4), -2);
        assert_eq!(px(f32::NAN), 0);
        assert_eq!(px(1.0e12), 1_000_000_000);
        assert_eq!(size(0.0), 1);
        assert_eq!(size(10.1), 11);
        assert_eq!(size(f32::INFINITY), 1);
        assert!((scale(144) - 1.5).abs() < 1e-6);
        assert!((scale(0) - 1.0).abs() < 1e-6);
        assert!((f(-3) + 3.0).abs() < 1e-6);
        assert!((fz(4) - 4.0).abs() < 1e-6);
    }
}
