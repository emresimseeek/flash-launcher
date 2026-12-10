//! Result text: 12 significant digits, plain decimal for exponents -6..=14, else
//! `<mantissa>e<exp>`; the copy text has no grouping, the shown text groups the integer part.

use std::fmt::Write as _;
use std::ops::RangeInclusive;

use super::DecimalSeparator;
use super::bases::{Base, exact_integer_magnitude, write_base};
use super::parse::CalcValue;
use crate::rates::CurrencyId;

/// Significant digits kept: hides floating-point representation noise (e.g. `0.1 + 0.2`) while
/// keeping full precision for everyday calculations.
const DIGITS: usize = 12;
/// Exclusive upper bound (`10^DIGITS`) for formatting exact integers without the float formatter.
const EXACT_PLAIN_INT_LIMIT: u64 = 1_000_000_000_000;
/// Significant digits shown for a fiat conversion result under 1 in magnitude.
const SMALL_RESULT_SIGNIFICANT: usize = 4;
/// Significant digits shown for a cryptocurrency result (trailing zeros dropped).
const COIN_SIGNIFICANT_DIGITS: usize = 8;
/// Stack buffer bytes for formatting scientific notation: "-1.23456789012e-308" is 19 bytes, so
/// 32 bytes fits every `f64` without heap allocation.
const STACK_BYTES: usize = 32;
/// Exponents formatted as plain decimals instead of scientific notation (`-6..=14`).
const PLAIN_EXPONENTS: RangeInclusive<i32> = -6..=14;
/// Minimum integer-digit count before thousands grouping separators are inserted.
const GROUP_FROM_DIGITS: usize = 4;

struct Stack {
    buf: [u8; STACK_BYTES],
    len: usize,
}

impl std::fmt::Write for Stack {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let end = self.len + s.len();
        let dst = self.buf.get_mut(self.len..end).ok_or(std::fmt::Error)?;
        dst.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// Appends the copy text of `value` (finite) to `out`.
pub(super) fn write_copy(value: f64, sep: DecimalSeparator, out: &mut String) {
    if value == 0.0 {
        // -0 is shown as 0.
        out.push('0');
        return;
    }
    if let Some((negative, mut mag)) = exact_integer_magnitude(value)
        && mag < EXACT_PLAIN_INT_LIMIT
    {
        // Exact integer within 12 significant digits (exponent 0..=11): format directly into a
        // stack buffer without invoking the floating-point scientific formatter.
        let mut buf = [0_u8; 16];
        let mut i = buf.len();
        while mag > 0 {
            i -= 1;
            let digit = (mag % 10) as u8;
            buf[i] = b'0' + digit;
            mag /= 10;
        }
        if negative {
            i -= 1;
            buf[i] = b'-';
        }
        if let Ok(text) = std::str::from_utf8(&buf[i..]) {
            out.push_str(text);
        }
        return;
    }
    let mut stack = Stack {
        buf: [0; STACK_BYTES],
        len: 0,
    };
    if write!(stack, "{:.*e}", DIGITS - 1, value.abs()).is_err() {
        return;
    }
    let text = stack.buf.get(..stack.len).unwrap_or_default();
    let Some(e_at) = text.iter().position(|&b| b == b'e') else {
        return;
    };
    let (mantissa, exponent) = text.split_at(e_at);
    let exponent: i32 = std::str::from_utf8(exponent.get(1..).unwrap_or_default())
        .ok()
        .and_then(|e| e.parse().ok())
        .unwrap_or(0);
    let mut digits = [b'0'; DIGITS];
    for (d, &m) in digits
        .iter_mut()
        .zip(mantissa.iter().filter(|b| b.is_ascii_digit()))
    {
        *d = m;
    }
    out.reserve(STACK_BYTES);
    if value < 0.0 {
        out.push('-');
    }
    let sep = char::from(sep.byte());
    if PLAIN_EXPONENTS.contains(&exponent) {
        plain(&digits, exponent, sep, out);
    } else {
        out.push(char::from(digits[0]));
        push_fraction(digits.get(1..).unwrap_or_default(), sep, out);
        out.push('e');
        let _ = write!(out, "{exponent}");
    }
}

fn plain(digits: &[u8; DIGITS], exponent: i32, sep: char, out: &mut String) {
    if let Ok(e) = usize::try_from(exponent) {
        let whole = e + 1;
        for i in 0..whole {
            out.push(char::from(digits.get(i).copied().unwrap_or(b'0')));
        }
        push_fraction(digits.get(whole..).unwrap_or_default(), sep, out);
    } else {
        out.push('0');
        let zeros = usize::try_from(-exponent - 1).unwrap_or(0);
        out.push(sep);
        let mark = out.len();
        for _ in 0..zeros {
            out.push('0');
        }
        for &d in digits {
            out.push(char::from(d));
        }
        trim_zeros(out, mark - sep.len_utf8());
    }
}

// The separator and the digits after it, without trailing zeros; nothing when all are zero.
fn push_fraction(fraction: &[u8], sep: char, out: &mut String) {
    let keep = fraction.len() - fraction.iter().rev().take_while(|&&d| d == b'0').count();
    if keep == 0 {
        return;
    }
    out.push(sep);
    for &d in fraction.get(..keep).unwrap_or_default() {
        out.push(char::from(d));
    }
}

// Drops trailing zeros after byte `sep_at` (the separator), and the separator when nothing is left.
fn trim_zeros(out: &mut String, sep_at: usize) {
    while out.len() > sep_at + 1 && out.ends_with('0') {
        out.pop();
    }
    if out.len() == sep_at + 1 {
        out.pop();
    }
}

/// Appends the shown form of `copy` to `out`: a plain decimal's integer part grouped in threes
/// from 4 digits on, with `,` for a dot locale and `.` for a comma locale.
pub(super) fn write_shown(copy: &str, sep: DecimalSeparator, out: &mut String) {
    if copy.contains('e') {
        out.push_str(copy);
        return;
    }
    let (sign, unsigned) = match copy.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", copy),
    };
    let sep_char = char::from(sep.byte());
    let (whole, rest) = unsigned.split_at(unsigned.find(sep_char).unwrap_or(unsigned.len()));
    if whole.len() < GROUP_FROM_DIGITS {
        out.push_str(copy);
        return;
    }
    let group = match sep {
        DecimalSeparator::Dot => ',',
        DecimalSeparator::Comma => '.',
    };
    out.reserve(copy.len() + whole.len() / 3);
    out.push_str(sign);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    out.push_str(rest);
}

/// Appends the copy and shown forms of `value` into `copy` and `shown`.
pub(super) fn write_calc_result(
    value: CalcValue,
    sep: DecimalSeparator,
    copy: &mut String,
    shown: &mut String,
) -> Option<()> {
    match value {
        CalcValue::Number(v) | CalcValue::Base(v, Base::Decimal) => {
            let start = copy.len();
            write_copy(v, sep, copy);
            write_shown(&copy[start..], sep, shown);
            Some(())
        }
        CalcValue::Quantity(v, unit) => {
            let start = copy.len();
            write_copy(v, sep, copy);
            write_shown(&copy[start..], sep, shown);
            let sym = unit.symbol();
            copy.push(' ');
            copy.push_str(sym);
            shown.push(' ');
            shown.push_str(sym);
            Some(())
        }
        CalcValue::Currency {
            value, currency, ..
        } => {
            let start = copy.len();
            write_currency_copy(value, currency, sep, copy);
            write_shown(&copy[start..], sep, shown);
            let code = currency.code();
            copy.push(' ');
            copy.push_str(code);
            shown.push(' ');
            shown.push_str(code);
            Some(())
        }
        CalcValue::Base(v, base) => {
            let start = copy.len();
            write_base(v, base, copy)?;
            shown.push_str(&copy[start..]);
            Some(())
        }
        CalcValue::Percent(v) => {
            let start = copy.len();
            write_copy(v, sep, copy);
            write_shown(&copy[start..], sep, shown);
            copy.push('%');
            shown.push('%');
            Some(())
        }
    }
}

/// Formats a currency amount without thousands grouping into `out`.
///
/// Fiat uses ISO minor units (`{:.N}`, IEEE 754 round half-to-even), switching to 4 significant
/// digits for non-zero magnitudes under 1. Coins use 8 significant digits with trailing zeros
/// dropped.
pub(super) fn write_currency_copy(
    value: f64,
    currency: CurrencyId,
    sep: DecimalSeparator,
    out: &mut String,
) {
    if !value.is_finite() || value == 0.0 {
        match currency {
            CurrencyId::Fiat(fiat) if fiat.minor_units() > 0 => {
                out.push('0');
                out.push(char::from(sep.byte()));
                for _ in 0..fiat.minor_units() {
                    out.push('0');
                }
            }
            _ => out.push('0'),
        }
        return;
    }
    match currency {
        CurrencyId::Fiat(fiat) => {
            let abs = value.abs();
            if abs < 1.0 {
                write_significant(value, SMALL_RESULT_SIGNIFICANT, sep, out);
            } else {
                let decimals = usize::from(fiat.minor_units());
                let mut stack = Stack {
                    buf: [0; STACK_BYTES],
                    len: 0,
                };
                if write!(stack, "{abs:.decimals$}").is_err() {
                    write_copy(value, sep, out);
                    return;
                }
                if value < 0.0 {
                    out.push('-');
                }
                let sep_char = char::from(sep.byte());
                for &b in stack.buf.get(..stack.len).unwrap_or_default() {
                    if b == b'.' {
                        out.push(sep_char);
                    } else {
                        out.push(char::from(b));
                    }
                }
            }
        }
        CurrencyId::Coin(_) => {
            write_significant(value, COIN_SIGNIFICANT_DIGITS, sep, out);
        }
    }
}

fn write_significant(value: f64, sig_digits: usize, sep: DecimalSeparator, out: &mut String) {
    let mut stack = Stack {
        buf: [0; STACK_BYTES],
        len: 0,
    };
    if write!(stack, "{:.*e}", sig_digits.saturating_sub(1), value.abs()).is_err() {
        return;
    }
    let text = stack.buf.get(..stack.len).unwrap_or_default();
    let Some(e_at) = text.iter().position(|&b| b == b'e') else {
        return;
    };
    let (mantissa, exponent) = text.split_at(e_at);
    let exponent: i32 = std::str::from_utf8(exponent.get(1..).unwrap_or_default())
        .ok()
        .and_then(|e| e.parse().ok())
        .unwrap_or(0);
    let mut digits = [b'0'; DIGITS];
    let n = sig_digits.min(DIGITS);
    for (d, &m) in digits[..n]
        .iter_mut()
        .zip(mantissa.iter().filter(|b| b.is_ascii_digit()))
    {
        *d = m;
    }
    if value < 0.0 {
        out.push('-');
    }
    let sep_char = char::from(sep.byte());
    if (-10..=14).contains(&exponent) {
        if let Ok(e) = usize::try_from(exponent) {
            let whole = e + 1;
            for i in 0..whole {
                out.push(char::from(digits.get(i).copied().unwrap_or(b'0')));
            }
            push_fraction(digits.get(whole..n).unwrap_or_default(), sep_char, out);
        } else {
            out.push('0');
            let zeros = usize::try_from(-exponent - 1).unwrap_or(0);
            out.push(sep_char);
            let mark = out.len();
            for _ in 0..zeros {
                out.push('0');
            }
            for &d in &digits[..n] {
                out.push(char::from(d));
            }
            trim_zeros(out, mark - sep_char.len_utf8());
        }
    } else {
        out.push(char::from(digits[0]));
        push_fraction(digits.get(1..n).unwrap_or_default(), sep_char, out);
        out.push('e');
        let _ = write!(out, "{exponent}");
    }
}

/// Whether `text` is a bare number in `write_copy`'s form (optional `-`, digits, optional
/// separator and digits, optional `e`, optional `-` and digits). Bare numbers paste with
/// `PASTE_CALC_RESULT`; everything else (units, bases, percents, times, dates) pastes with
/// `PASTE_TEXT`.
pub(crate) fn is_number_copy(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'-'));
    let whole_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i == whole_start {
        return false;
    }
    if matches!(bytes.get(i), Some(b'.' | b',')) {
        i += 1;
        let frac_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == frac_start {
            return false;
        }
    }
    if bytes.get(i) == Some(&b'e') {
        i += 1;
        if bytes.get(i) == Some(&b'-') {
            i += 1;
        }
        let exp_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == bytes.len()
}

#[cfg(test)]
mod tests {
    use super::{DecimalSeparator, write_copy, write_shown};

    fn format_pair(value: f64, sep: DecimalSeparator) -> (String, String) {
        let mut copy = String::new();
        let mut shown = String::new();
        write_copy(value, sep, &mut copy);
        write_shown(&copy, sep, &mut shown);
        (copy, shown)
    }

    #[test]
    fn exact_integer_fast_path_matches_plain_and_grouped_boundaries() {
        assert_eq!(
            format_pair(0.0, DecimalSeparator::Dot),
            ("0".into(), "0".into())
        );
        assert_eq!(
            format_pair(-0.0, DecimalSeparator::Dot),
            ("0".into(), "0".into())
        );
        assert_eq!(
            format_pair(42.0, DecimalSeparator::Dot),
            ("42".into(), "42".into())
        );
        assert_eq!(
            format_pair(-999.0, DecimalSeparator::Dot),
            ("-999".into(), "-999".into())
        );
        assert_eq!(
            format_pair(12_345_670.0, DecimalSeparator::Dot),
            ("12345670".into(), "12,345,670".into())
        );
        assert_eq!(
            format_pair(-12_345_670.0, DecimalSeparator::Comma),
            ("-12345670".into(), "-12.345.670".into())
        );
        assert_eq!(
            format_pair(999_999_999_999.0, DecimalSeparator::Dot),
            ("999999999999".into(), "999,999,999,999".into())
        );
        assert_eq!(
            format_pair(1_000_000_000_000.0, DecimalSeparator::Dot),
            ("1000000000000".into(), "1,000,000,000,000".into())
        );
        assert_eq!(
            format_pair(1e15, DecimalSeparator::Dot),
            ("1e15".into(), "1e15".into())
        );
    }
}
