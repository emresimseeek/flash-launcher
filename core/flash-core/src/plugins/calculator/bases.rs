//! Number base literals (`0x`, `0b`, `0o`) and integer base formatting (`hex`, `binary`, `octal`,
//! `decimal`, and `base N` for radices 2..=36).

use std::fmt::Write as _;

/// Largest integer magnitude that `f64` represents both exactly and distinctly (`2^53 - 1`):
/// `2^53` is also where `2^53 + 1` rounds, so accepting `2^53` would silently format
/// `9007199254740993` as `0x20000000000000`, a wrong answer with no sign of it.
pub(super) const MAX_EXACT_INTEGER: u64 = (1_u64 << 53) - 1;

/// Minimum and maximum radix accepted by `base <N>`.
const MIN_RADIX: u32 = 2;
const MAX_RADIX: u32 = 36;
/// Base-2 representation of `MAX_EXACT_INTEGER` is 53 digits, so 64 bytes fits every radix.
const RADIX_BUF_BYTES: usize = 64;

/// Output number base for conversion targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Base {
    Hex,
    Binary,
    Octal,
    Decimal,
    /// Arbitrary radix in `2..=36` other than 2, 8, 10, 16.
    Radix(u32),
}

/// Resolves a single-word base target name (ASCII case-insensitive).
pub(super) fn lookup_base_name(word: &str) -> Option<Base> {
    match word.len() {
        3 => {
            if word.eq_ignore_ascii_case("hex") {
                Some(Base::Hex)
            } else if word.eq_ignore_ascii_case("bin") {
                Some(Base::Binary)
            } else if word.eq_ignore_ascii_case("oct") {
                Some(Base::Octal)
            } else if word.eq_ignore_ascii_case("dec") {
                Some(Base::Decimal)
            } else {
                None
            }
        }
        5 => word.eq_ignore_ascii_case("octal").then_some(Base::Octal),
        6 => word.eq_ignore_ascii_case("binary").then_some(Base::Binary),
        7 => word
            .eq_ignore_ascii_case("decimal")
            .then_some(Base::Decimal),
        11 => word
            .eq_ignore_ascii_case("hexadecimal")
            .then_some(Base::Hex),
        _ => None,
    }
}

/// Whether `word` can begin a base conversion target after `in` (used by the `in` look-ahead to
/// distinguish `255 in hex` / `255 in base 7` from `5 ft + 3 in`).
pub(super) fn is_base_target_start(word: &str) -> bool {
    lookup_base_name(word).is_some() || word.eq_ignore_ascii_case("base")
}

/// Resolves the numeric radix after `base` (e.g. `255 to base 7`).
pub(super) fn base_from_radix(text: &str) -> Option<Base> {
    let radix: u32 = text.parse().ok()?;
    if !(MIN_RADIX..=MAX_RADIX).contains(&radix) {
        return None;
    }
    Some(match radix {
        2 => Base::Binary,
        8 => Base::Octal,
        10 => Base::Decimal,
        16 => Base::Hex,
        other => Base::Radix(other),
    })
}

/// Checks that `value` is a finite integer within `±MAX_EXACT_INTEGER` and returns its sign and
/// unsigned magnitude.
pub(super) fn exact_integer_magnitude(value: f64) -> Option<(bool, u64)> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    let mag = value.abs();
    // `MAX_EXACT_INTEGER` is `2^53 - 1`, which converts to `f64` with no rounding.
    #[expect(
        clippy::cast_precision_loss,
        reason = "2^53 - 1 has 53 significant bits and is exact in IEEE 754 binary64"
    )]
    let limit = MAX_EXACT_INTEGER as f64;
    if mag > limit {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "mag is non-negative, finite, integral, and <= 2^53 - 1"
    )]
    let unsigned = mag as u64;
    let negative = value < 0.0 && unsigned != 0;
    Some((negative, unsigned))
}

/// Formats an already-validated integer `value` in `base` (except `Base::Decimal`, which uses
/// normal decimal formatting) into `out`.
pub(super) fn write_base(value: f64, base: Base, out: &mut String) -> Option<()> {
    let (negative, mag) = exact_integer_magnitude(value)?;
    if negative {
        out.push('-');
    }
    match base {
        Base::Hex => {
            let _ = write!(out, "0x{mag:X}");
        }
        Base::Binary => {
            let _ = write!(out, "0b{mag:b}");
        }
        Base::Octal => {
            let _ = write!(out, "0o{mag:o}");
        }
        Base::Decimal => {
            let _ = write!(out, "{mag}");
        }
        Base::Radix(radix) => write_radix(mag, u64::from(radix), out),
    }
    Some(())
}

fn write_radix(mut mag: u64, radix: u64, out: &mut String) {
    const DIGITS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    if mag == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0_u8; RADIX_BUF_BYTES];
    let mut i = buf.len();
    while mag > 0 && i > 0 {
        i -= 1;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "remainder of division by radix <= 36 always fits in usize"
        )]
        let digit = (mag % radix) as usize;
        buf[i] = DIGITS[digit];
        mag /= radix;
    }
    if let Ok(text) = std::str::from_utf8(&buf[i..]) {
        out.push_str(text);
    }
}
