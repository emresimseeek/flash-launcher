//! Calculator precheck and pure evaluation entry points.

use crate::rates::{RateSource, RatesNeed, lookup_currency};

use super::{
    DEFAULT_REM_PX, Locale, clock_forms, date_forms, format, locale, math_fns, parse, units,
};

/// The decimal separator the app passes from the OS locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DecimalSeparator {
    /// `.`, with `,` grouping in shown text.
    #[default]
    Dot,
    /// `,`, with `.` grouping in shown text.
    Comma,
}

/// One calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluated {
    /// What Enter copies: 12 significant digits, the configured separator, no grouping.
    pub copy: String,
    /// What the row shows: `copy` with the integer part grouped in threes.
    pub shown: String,
}

/// Whether `text` could be a calculation at all; allocates nothing.
#[must_use]
pub fn precheck(text: &str, sep: DecimalSeparator) -> bool {
    let bytes = text.as_bytes();
    let Some(lead_pos) = bytes.iter().position(|b| !matches!(b, b' ' | b'\t')) else {
        return false;
    };
    let trimmed = &bytes[lead_pos..];
    let sep_byte = sep.byte();
    if let Some((sym_len, _)) = units::lookup_currency_symbol(trimmed) {
        let mut rest = &trimmed[sym_len..];
        while let Some(b' ' | b'\t') = rest.first() {
            rest = &rest[1..];
        }
        let Some(&next) = rest.first() else {
            return false;
        };
        if next.is_ascii_digit()
            || (next == sep_byte && rest.get(1).is_some_and(u8::is_ascii_digit))
        {
            return true;
        }
        if next != b'(' {
            return false;
        }
    } else {
        let c = bytes[lead_pos];
        let leads = c.is_ascii_digit() || c == sep_byte || matches!(c, b'(' | b'-' | b'+');
        if !leads {
            return math_fns::starts_with_math_lead(trimmed) || has_time_or_date_keyword(trimmed);
        }
    }
    // Single-pass byte scan for ASCII operators, UTF-8 `×`/`÷` lead byte (0xC3), `x`/`X`, or
    // word-separating whitespace/`)`: digit-led single words like `"42"` or `"1password"` avoid
    // four separate rescans.
    let mut has_c3 = false;
    let mut has_x = false;
    let mut has_sep = false;
    for &b in bytes {
        match b {
            b'+' | b'-' | b'*' | b'/' | b'^' | b'%' | b'!' => return true,
            0xC3 => has_c3 = true,
            b'x' | b'X' => has_x = true,
            b' ' | b'\t' | b')' => has_sep = true,
            _ => {}
        }
    }
    if has_c3 && bytes.windows(2).any(|w| matches!(w, [0xC3, 0x97 | 0xB7])) {
        return true;
    }
    has_base_prefix(trimmed)
        || (has_x && has_times_x(bytes, sep_byte))
        || (has_sep
            && (has_conversion_or_helper_word(trimmed) || has_trailing_currency_word(trimmed)))
}

/// Checks whether a digit-led query ends with `<space><currency_word>` (e.g. `100 usd`, `0.5 btc`).
/// Allocates nothing and returns immediately on single-token inputs like `1password` or `42`.
fn has_trailing_currency_word(trimmed: &[u8]) -> bool {
    let Some(sep_at) = trimmed.iter().position(|&b| matches!(b, b' ' | b'\t')) else {
        return false;
    };
    let mut rest = &trimmed[sep_at + 1..];
    while let Some(b' ' | b'\t') = rest.first() {
        rest = &rest[1..];
    }
    while let Some(b' ' | b'\t') = rest.last() {
        rest = &rest[..rest.len() - 1];
    }
    if !(2..=8).contains(&rest.len()) || !rest.iter().all(u8::is_ascii_alphabetic) {
        return false;
    }
    std::str::from_utf8(rest).is_ok_and(|w| lookup_currency(w).is_some())
}

fn has_base_prefix(trimmed: &[u8]) -> bool {
    let mut i = 0;
    while let Some(b' ' | b'\t' | b'(' | b'+' | b'-') = trimmed.get(i) {
        i += 1;
    }
    let [b'0', prefix, digit, ..] = &trimmed[i..] else {
        return false;
    };
    match prefix {
        b'x' | b'X' => digit.is_ascii_hexdigit(),
        b'b' | b'B' => matches!(digit, b'0' | b'1'),
        b'o' | b'O' => matches!(digit, b'0'..=b'7'),
        _ => false,
    }
}

fn has_times_x(bytes: &[u8], sep_byte: u8) -> bool {
    for (i, &b) in bytes.iter().enumerate() {
        if !matches!(b, b'x' | b'X') {
            continue;
        }
        let Some(&prev) = i.checked_sub(1).and_then(|p| bytes.get(p)) else {
            continue;
        };
        let Some(&next) = bytes.get(i + 1) else {
            continue;
        };
        let prev_ok = prev.is_ascii_digit() || matches!(prev, b')' | b' ' | b'\t');
        let next_ok = next.is_ascii_digit()
            || next == sep_byte
            || matches!(next, b'(' | b'+' | b'-' | b' ' | b'\t')
            || units::lookup_currency_symbol(&bytes[i + 1..]).is_some();
        if prev_ok && next_ok {
            return true;
        }
    }
    false
}

fn has_conversion_or_helper_word(trimmed: &[u8]) -> bool {
    let Some(sep_at) = trimmed
        .iter()
        .position(|&b| matches!(b, b' ' | b'\t' | b')'))
    else {
        return false;
    };
    let rest = &trimmed[sep_at + 1..];
    let mut i = 0;
    while i < rest.len() {
        while i < rest.len() && matches!(rest[i], b' ' | b'\t' | b')') {
            i += 1;
        }
        let start = i;
        while i < rest.len() && !matches!(rest[i], b' ' | b'\t' | b')') {
            i += 1;
        }
        let word = &rest[start..i];
        let matched = match word.len() {
            2 => {
                word.eq_ignore_ascii_case(b"in")
                    || word.eq_ignore_ascii_case(b"to")
                    || word.eq_ignore_ascii_case(b"as")
                    || word.eq_ignore_ascii_case(b"of")
                    || word.eq_ignore_ascii_case(b"on")
            }
            3 => word.eq_ignore_ascii_case(b"off"),
            4 => word.eq_ignore_ascii_case(b"into"),
            _ => false,
        };
        if matched {
            return true;
        }
    }
    false
}

/// Keyword scan for letter-led date/time queries; allocates nothing.
fn has_time_or_date_keyword(trimmed: &[u8]) -> bool {
    let Some(&first) = trimmed.first() else {
        return false;
    };
    let is_letter = first.is_ascii_alphabetic() || first >= 0x80;
    if !is_letter {
        return false;
    }
    // Every letter-led time or date form has at least two words (bare words never match).
    let Some(ws) = trimmed.iter().position(|b| matches!(b, b' ' | b'\t')) else {
        return false;
    };
    let first_word = &trimmed[..ws];
    // Skip trailing whitespace to verify there is a second word.
    let rest_end = if matches!(trimmed.last(), Some(b' ' | b'\t')) {
        trimmed
            .iter()
            .rposition(|b| !matches!(b, b' ' | b'\t'))
            .map_or(0, |i| i + 1)
    } else {
        trimmed.len()
    };
    if rest_end <= ws {
        return false;
    }
    let trimmed = &trimmed[..rest_end];

    // Step 1: first-byte mask for leading date/time keywords (d, l, n, t, u, w, y).
    if matches!(
        first.to_ascii_lowercase(),
        b'd' | b'l' | b'n' | b't' | b'u' | b'w' | b'y'
    ) {
        let matched = match first_word.len() {
            3 => first_word.eq_ignore_ascii_case(b"now"),
            4 => {
                first_word.eq_ignore_ascii_case(b"time")
                    || first_word.eq_ignore_ascii_case(b"days")
                    || first_word.eq_ignore_ascii_case(b"week")
                    || first_word.eq_ignore_ascii_case(b"unix")
                    || first_word.eq_ignore_ascii_case(b"next")
                    || first_word.eq_ignore_ascii_case(b"last")
                    || first_word.eq_ignore_ascii_case(b"this")
            }
            5 => first_word.eq_ignore_ascii_case(b"today"),
            8 => first_word.eq_ignore_ascii_case(b"tomorrow"),
            9 => first_word.eq_ignore_ascii_case(b"yesterday"),
            _ => false,
        };
        if matched {
            return true;
        }
    }

    // Step 2: trailing `time` or `now` (`<place> time`, `<place> now`).
    let last_start = trimmed
        .iter()
        .rposition(|b| matches!(b, b' ' | b'\t'))
        .map_or(0, |i| i + 1);
    let last_word = &trimmed[last_start..];
    match last_word.len() {
        3 => last_word.eq_ignore_ascii_case(b"now"),
        4 => last_word.eq_ignore_ascii_case(b"time"),
        _ => false,
    }
}

pub(super) enum EvaluatedKind {
    Calc {
        value: parse::CalcValue,
        refresh: RatesNeed,
    },
    RatesMissing(RatesNeed),
    Time(clock_forms::TimeValue),
    Date(date_forms::DateValue),
}

pub(super) fn evaluate_any(
    text: &str,
    sep: DecimalSeparator,
    rem_px: u32,
    now_ms: i64,
    locale: &locale::ResolvedLocale,
    rates: Option<parse::RatesEvalCtx<'_>>,
) -> Option<EvaluatedKind> {
    let bytes = text.as_bytes();
    let lead_pos = bytes.iter().position(|b| !matches!(b, b' ' | b'\t'))?;
    let lead = bytes[lead_pos];
    let numeric_lead = lead.is_ascii_digit()
        || lead == sep.byte()
        || matches!(lead, b'(' | b'-' | b'+')
        || units::lookup_currency_symbol(&bytes[lead_pos..]).is_some()
        || math_fns::starts_with_math_lead(&bytes[lead_pos..]);
    if numeric_lead && let Some(outcome) = parse::evaluate_with_rates(text, sep, rem_px, rates) {
        return Some(match outcome {
            parse::CalcEvalOutcome::Value { value, refresh } => {
                EvaluatedKind::Calc { value, refresh }
            }
            parse::CalcEvalOutcome::RatesMissing(need) => EvaluatedKind::RatesMissing(need),
        });
    }
    if let Some(v) =
        clock_forms::evaluate_time_form(text, now_ms, locale.zone.as_ref(), locale.hour_cycle)
    {
        return Some(EvaluatedKind::Time(v));
    }
    date_forms::evaluate_date_form(text, now_ms, locale.zone.as_ref()).map(EvaluatedKind::Date)
}

pub(super) struct EvalInput<'a> {
    pub(super) sep: DecimalSeparator,
    pub(super) rem_px: u32,
    pub(super) now_ms: i64,
    pub(super) locale: &'a locale::ResolvedLocale,
    pub(super) rates: Option<parse::RatesEvalCtx<'a>>,
}

pub(super) fn write_any_result(
    text: &str,
    input: &EvalInput<'_>,
    copy: &mut String,
    shown: &mut String,
) -> Option<RateSource> {
    match evaluate_any(
        text,
        input.sep,
        input.rem_px,
        input.now_ms,
        input.locale,
        input.rates,
    )? {
        EvaluatedKind::Calc { value, .. } => {
            let source = match value {
                parse::CalcValue::Currency { source, .. } => source,
                _ => RateSource::Identity,
            };
            format::write_calc_result(value, input.sep, copy, shown)?;
            Some(source)
        }
        EvaluatedKind::RatesMissing(_) => None,
        EvaluatedKind::Time(v) => {
            clock_forms::write_time_result(v, copy, shown);
            Some(RateSource::Identity)
        }
        EvaluatedKind::Date(v) => {
            date_forms::write_date_result(v, copy, shown);
            Some(RateSource::Identity)
        }
    }
}

/// The result of `text` when it is a complete calculation, else `None` (using `DEFAULT_REM_PX`).
#[must_use]
pub fn evaluate(text: &str, sep: DecimalSeparator) -> Option<Evaluated> {
    evaluate_with_rem(text, sep, DEFAULT_REM_PX)
}

/// The result of `text` using an explicit CSS `rem_px` scale, else `None`.
#[must_use]
pub fn evaluate_with_rem(text: &str, sep: DecimalSeparator, rem_px: u32) -> Option<Evaluated> {
    let mut copy = String::new();
    let mut shown = String::new();
    let value = parse::evaluate_value(text, sep, rem_px)?;
    format::write_calc_result(value, sep, &mut copy, &mut shown)?;
    Some(Evaluated { copy, shown })
}

/// Evaluates `text` with explicit clock and locale context (arithmetic, units, bases, dates, times).
#[must_use]
pub fn evaluate_at(
    text: &str,
    sep: DecimalSeparator,
    rem_px: u32,
    now_ms: i64,
    locale: &Locale,
) -> Option<Evaluated> {
    let (resolved, _) = locale::ResolvedLocale::resolve(locale);
    let mut copy = String::new();
    let mut shown = String::new();
    let input = EvalInput {
        sep,
        rem_px,
        now_ms,
        locale: &resolved,
        rates: None,
    };
    write_any_result(text, &input, &mut copy, &mut shown)?;
    Some(Evaluated { copy, shown })
}
