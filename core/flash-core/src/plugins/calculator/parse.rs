//! Recursive descent over a streaming lexer with two-token lookahead. Nothing is allocated for
//! `.`-separated numbers, base literals, units, or rejected words; a comma number longer than the
//! stack buffer is the only exception.
//!
//! ```text
//! query        := sum [CONV target]
//!               | pct ('of' | 'off' | 'on') sum
//!               | sum 'as' '%' 'of' sum
//! target       := unit | base_name | 'base' integer
//! sum          := product (('+' | '-') product)*
//! product      := unary (('*' | '×' | 'x' | 'X' | '/' | '÷') unary)*
//! unary        := ('-' | '+') unary | power
//! power        := postfix ('^' unary)?
//! postfix      := primary '%'?
//! primary      := number [unit] | base_literal | '(' sum ')'
//! number       := DIGITS (SEP DIGITS)? | SEP DIGITS
//! base_literal := '0x' HEX+ | '0b' [01]+ | '0o' [0-7]+
//! ```

use super::DecimalSeparator;
use super::bases::{
    Base, base_from_radix, exact_integer_magnitude, is_base_target_start, lookup_base_name,
};
use super::math_fns::{MAX_FN_ARGS, eval_math_fn, factorial, lookup_math_const, lookup_math_fn};
use super::percent::{apply_percent_op, as_percent_of, lookup_percent_op};
use super::quantity::{
    ConvertedTarget, Quantity, ResolvedUnit, add_sub, convert_to_target, mul_div, power, unary_sign,
};
use super::units::{
    ShorthandScale, UnitId, UnitMatch, lookup_currency_symbol, lookup_two_word_unit,
    lookup_unit_or_currency,
};
use crate::rates::{CurrencyId, RateLookup, RateSource, RatesNeed, RatesSnapshot, lookup_rate};

/// Most nested parentheses, unary signs and `^` links together. A stack overflow is not caught by
/// `catch_unwind` and would take the host app down, so this cap must never be removed.
pub(super) const MAX_DEPTH: u32 = 32;
/// Most tokens in one expression: caps parsing work per keystroke on adversarial input.
pub(super) const MAX_TOKENS: u32 = 256;
/// Maximum currency conversion pairs allowed in a single expression.
pub(super) const MAX_RATE_PAIRS: u8 = 4;
/// Stack buffer bytes for replacing `,` with `.` in comma-decimal numbers without allocating;
/// longer numbers fall back to a heap `String`.
const NUMBER_BUF_BYTES: usize = 64;

impl DecimalSeparator {
    pub(super) fn byte(self) -> u8 {
        match self {
            DecimalSeparator::Dot => b'.',
            DecimalSeparator::Comma => b',',
        }
    }
}

/// The evaluated value of a valid calculation, before formatting.
#[derive(Debug, Clone, Copy)]
pub(super) enum CalcValue {
    Number(f64),
    Quantity(f64, UnitId),
    Currency {
        value: f64,
        currency: CurrencyId,
        source: RateSource,
    },
    Base(f64, Base),
    Percent(f64),
}

/// Optional rates context supplied when `FLASH_CONFIG_FLAG_RATES` and `online_rates` are on.
#[derive(Clone, Copy)]
pub(super) struct RatesEvalCtx<'a> {
    pub(super) snap: &'a RatesSnapshot,
    pub(super) now_s: i64,
    pub(super) local_currency: Option<CurrencyId>,
}

/// Outcome of evaluating a numeric/unit/currency expression.
#[derive(Debug, Clone, Copy)]
pub(super) enum CalcEvalOutcome {
    /// Complete value (with optional background refresh need for stale cached rates).
    Value {
        value: CalcValue,
        refresh: RatesNeed,
    },
    /// Valid currency expression whose rate(s) are not yet in the snapshot.
    RatesMissing(RatesNeed),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok<'a> {
    Num(&'a str),
    ScaledNum(&'a str, ShorthandScale),
    BaseLit(u64),
    CurrencySym(CurrencyId),
    Word(&'a str),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Bang,
    ArgSep,
    Open,
    Close,
    End,
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    sep: DecimalSeparator,
    rem_px: u32,
    rates: Option<RatesEvalCtx<'a>>,
    peeked: [Option<Tok<'a>>; 2],
    tokens: u32,
    depth: u32,
    /// True once an operator, `%`, base literal, conversion, or percent helper was seen.
    has_trigger: bool,
    rate_pairs: u8,
    rate_source: Option<RateSource>,
    missing_need: RatesNeed,
    refresh_need: RatesNeed,
    rate_unsupported: bool,
}

/// Evaluates `text` when it parses completely under the grammar caps and triggers a calculation;
/// returns `None` otherwise, including for non-finite values or incompatible units.
pub(super) fn evaluate_value(text: &str, sep: DecimalSeparator, rem_px: u32) -> Option<CalcValue> {
    match evaluate_with_rates(text, sep, rem_px, None)? {
        CalcEvalOutcome::Value { value, .. } => Some(value),
        CalcEvalOutcome::RatesMissing(_) => None,
    }
}

/// Evaluates `text` with optional currency-rate context.
pub(super) fn evaluate_with_rates(
    text: &str,
    sep: DecimalSeparator,
    rem_px: u32,
    rates: Option<RatesEvalCtx<'_>>,
) -> Option<CalcEvalOutcome> {
    let mut p = Parser {
        text,
        pos: 0,
        sep,
        rem_px,
        rates,
        peeked: [None, None],
        tokens: 0,
        depth: 0,
        has_trigger: false,
        rate_pairs: 0,
        rate_source: None,
        missing_need: RatesNeed::default(),
        refresh_need: RatesNeed::default(),
        rate_unsupported: false,
    };
    let val = p.query()?;
    if p.rate_unsupported {
        return None;
    }
    if !p.missing_need.is_empty() {
        return Some(CalcEvalOutcome::RatesMissing(p.missing_need));
    }
    Some(CalcEvalOutcome::Value {
        value: val,
        refresh: p.refresh_need,
    })
}

fn is_conversion_word(word: &str) -> bool {
    match word.len() {
        2 => {
            word.eq_ignore_ascii_case("in")
                || word.eq_ignore_ascii_case("to")
                || word.eq_ignore_ascii_case("as")
        }
        4 => word.eq_ignore_ascii_case("into"),
        _ => false,
    }
}

fn is_keyword_not_unit(word: &str) -> bool {
    match word.len() {
        2 => {
            word.eq_ignore_ascii_case("to")
                || word.eq_ignore_ascii_case("as")
                || word.eq_ignore_ascii_case("of")
                || word.eq_ignore_ascii_case("on")
        }
        3 => word.eq_ignore_ascii_case("off"),
        4 => word.eq_ignore_ascii_case("into"),
        _ => false,
    }
}

impl<'a> Parser<'a> {
    fn convert_currency(&mut self, value: f64, from: CurrencyId, to: CurrencyId) -> Option<f64> {
        if from == to {
            return value.is_finite().then_some(value);
        }
        let ctx = self.rates?;
        self.rate_pairs = self.rate_pairs.saturating_add(1);
        if self.rate_pairs > MAX_RATE_PAIRS {
            return None;
        }
        match lookup_rate(from, to, ctx.snap, ctx.now_s) {
            RateLookup::Ready {
                factor,
                source,
                refresh,
            } => {
                self.refresh_need.merge(refresh);
                self.record_rate_source(source);
                let out = value * factor;
                out.is_finite().then_some(out)
            }
            RateLookup::Missing(need) => {
                self.missing_need.merge(need);
                // Return the non-zero input (when finite) as a placeholder so downstream division
                // checks (e.g. `5 usd as % of 10 eur`) do not trip a false div-by-zero before
                // the caller surfaces `RatesMissing(need)`, while `0 usd as % of 0 eur` still fails.
                value.is_finite().then_some(value)
            }
            RateLookup::Unsupported => {
                self.rate_unsupported = true;
                None
            }
        }
    }

    fn record_rate_source(&mut self, next: RateSource) {
        self.rate_source = Some(match (self.rate_source, next) {
            (Some(RateSource::EcbDirect(a)), RateSource::EcbDirect(b)) => {
                RateSource::EcbDirect(crate::rates::fresh::min_date(a, b))
            }
            (
                Some(RateSource::EcbDirect(a) | RateSource::EcbViaEur(a)),
                RateSource::EcbDirect(b) | RateSource::EcbViaEur(b),
            ) => RateSource::EcbViaEur(crate::rates::fresh::min_date(a, b)),
            (Some(RateSource::Frankfurter(a)), RateSource::Frankfurter(b)) => {
                RateSource::Frankfurter(crate::rates::fresh::min_date(a, b))
            }
            (Some(s), RateSource::Identity) | (_, s) => s,
        });
    }

    fn query(&mut self) -> Option<CalcValue> {
        let lhs = self.sum()?;
        match self.peek()? {
            Tok::End => {
                if !self.has_trigger {
                    // Bare `<amount> <currency>` converts automatically into the user's local currency.
                    if let Some(UnitMatch::Currency(from)) = lhs.unit
                        && let Some(ctx) = self.rates
                        && let Some(target) = ctx.local_currency
                        && target != from
                    {
                        let value = self.convert_currency(lhs.v, from, target)?;
                        let source = self.rate_source.unwrap_or(RateSource::Identity);
                        return Some(CalcValue::Currency {
                            value,
                            currency: target,
                            source,
                        });
                    }
                    return None;
                }
                let (v, unit) = lhs.resolve_final()?;
                match unit {
                    ResolvedUnit::Unit(unit) => Some(CalcValue::Quantity(v, unit)),
                    ResolvedUnit::Currency(currency) => Some(CalcValue::Currency {
                        value: v,
                        currency,
                        source: self.rate_source.unwrap_or(RateSource::Identity),
                    }),
                    ResolvedUnit::Unitless => Some(CalcValue::Number(v)),
                }
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("as") && self.peek2() == Some(Tok::Percent) => {
                self.parse_as_percent_of(lhs)
            }
            Tok::Word(w)
                if lhs.is_bare_percent && lhs.unit.is_none() && lookup_percent_op(w).is_some() =>
            {
                let op = lookup_percent_op(w)?;
                self.next()?;
                let rhs = self.sum()?;
                if self.next()? != Tok::End {
                    return None;
                }
                let (value, unit) = apply_percent_op(op, lhs.v, rhs)?;
                Some(match unit {
                    ResolvedUnit::Unit(id) => CalcValue::Quantity(value, id),
                    ResolvedUnit::Currency(currency) => CalcValue::Currency {
                        value,
                        currency,
                        source: self.rate_source.unwrap_or(RateSource::Identity),
                    },
                    ResolvedUnit::Unitless => CalcValue::Number(value),
                })
            }
            Tok::Word(w) if is_conversion_word(w) => self.parse_conversion(lhs),
            _ => None,
        }
    }

    fn parse_as_percent_of(&mut self, lhs: Quantity) -> Option<CalcValue> {
        self.next()?; // "as"
        self.next()?; // "%"
        let Tok::Word(of_word) = self.next()? else {
            return None;
        };
        if !of_word.eq_ignore_ascii_case("of") {
            return None;
        }
        let rhs = self.sum()?;
        if self.next()? != Tok::End {
            return None;
        }
        let rem_px = self.rem_px;
        let pct = as_percent_of(lhs, rhs, rem_px, |v, from, to| {
            self.convert_currency(v, from, to)
        })?;
        Some(CalcValue::Percent(pct))
    }

    fn parse_conversion(&mut self, lhs: Quantity) -> Option<CalcValue> {
        let Tok::Word(conv) = self.next()? else {
            return None;
        };
        if !is_conversion_word(conv) {
            return None;
        }
        let target = match self.next()? {
            Tok::Word(first) => {
                if let BaseTarget::Base(base) = self.try_base_target(first)? {
                    let val = lhs.as_scalar()?;
                    if self.next()? != Tok::End {
                        return None;
                    }
                    if base == Base::Decimal {
                        return val.is_finite().then_some(CalcValue::Number(val));
                    }
                    exact_integer_magnitude(val)?;
                    return Some(CalcValue::Base(val, base));
                }
                self.resolve_unit_target(first)?
            }
            Tok::CurrencySym(currency) => {
                self.rates?;
                UnitMatch::Currency(currency)
            }
            _ => return None,
        };
        if self.next()? != Tok::End {
            return None;
        }
        let rem_px = self.rem_px;
        match convert_to_target(lhs, target, rem_px, |v, from, to| {
            self.convert_currency(v, from, to)
        })? {
            ConvertedTarget::Unit(value, unit) => Some(CalcValue::Quantity(value, unit)),
            ConvertedTarget::Currency(value, currency) => Some(CalcValue::Currency {
                value,
                currency,
                source: self.rate_source.unwrap_or(RateSource::Identity),
            }),
        }
    }

    /// Distinguishes a base conversion target (`hex`, `binary`, `base 7`) from a unit target,
    /// returning `None` on a malformed `base <bad>`.
    fn try_base_target(&mut self, first: &str) -> Option<BaseTarget> {
        if let Some(base) = lookup_base_name(first) {
            return Some(BaseTarget::Base(base));
        }
        if first.eq_ignore_ascii_case("base") {
            let Tok::Num(radix_text) = self.next()? else {
                return None;
            };
            let base = base_from_radix(radix_text)?;
            return Some(BaseTarget::Base(base));
        }
        Some(BaseTarget::NotBase)
    }

    fn resolve_unit_target(&mut self, first: &str) -> Option<UnitMatch> {
        if let Some(Tok::Word(second)) = self.peek()
            && let Some(id) = lookup_two_word_unit(first, second)
        {
            self.next()?;
            self.tokens = self.tokens.saturating_sub(1);
            return Some(UnitMatch::One(id));
        }
        lookup_unit_or_currency(first, self.rates.is_some())
    }

    fn lex(&mut self) -> Option<Tok<'a>> {
        let bytes = self.text.as_bytes();
        while let Some(b' ' | b'\t') = bytes.get(self.pos) {
            self.pos += 1;
        }
        let Some(&c) = bytes.get(self.pos) else {
            return Some(Tok::End);
        };
        self.tokens += 1;
        if self.tokens > MAX_TOKENS {
            return None;
        }
        let sep = self.sep.byte();
        let tok = match c {
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'/' => Tok::Slash,
            b'^' => Tok::Caret,
            b'%' => Tok::Percent,
            b'!' => Tok::Bang,
            b';' => Tok::ArgSep,
            b',' if self.sep == DecimalSeparator::Dot
                || bytes
                    .get(self.pos + 1)
                    .is_some_and(|&n| matches!(n, b' ' | b'\t')) =>
            {
                Tok::ArgSep
            }
            b'(' => Tok::Open,
            b')' => Tok::Close,
            b'0' => return self.zero_or_base_literal(),
            c if c.is_ascii_digit() || c == sep => return self.number(),
            b'x' | b'X' if !bytes.get(self.pos + 1).is_some_and(u8::is_ascii_alphabetic) => {
                Tok::Star
            }
            // `×` (C3 97) and `÷` (C3 B7) are the signs people type or paste.
            0xC3 => {
                let tok = match bytes.get(self.pos + 1) {
                    Some(0x97) => Tok::Star,
                    Some(0xB7) => Tok::Slash,
                    _ => return None,
                };
                self.pos += 2;
                return Some(tok);
            }
            _ => {
                if let Some((sym_len, currency)) = lookup_currency_symbol(&bytes[self.pos..]) {
                    self.pos += sym_len;
                    return Some(Tok::CurrencySym(currency));
                }
                return self.lex_word();
            }
        };
        self.pos += 1;
        Some(tok)
    }

    fn zero_or_base_literal(&mut self) -> Option<Tok<'a>> {
        let bytes = self.text.as_bytes();
        let radix = match bytes.get(self.pos + 1) {
            Some(b'x' | b'X') => Some(16_u32),
            Some(b'b' | b'B') => Some(2_u32),
            Some(b'o' | b'O') => Some(8_u32),
            _ => None,
        };
        if let Some(radix) = radix
            && bytes
                .get(self.pos + 2)
                .is_some_and(|&b| is_radix_digit(b, radix))
        {
            let digit_start = self.pos + 2;
            let mut end = digit_start;
            while let Some(&b) = bytes.get(end) {
                if is_radix_digit(b, radix) {
                    end += 1;
                } else {
                    break;
                }
            }
            // Reject trailing alphanumeric characters such as `0b102` or `0xffg`.
            if bytes.get(end).is_some_and(u8::is_ascii_alphanumeric) {
                return None;
            }
            let digits = self.text.get(digit_start..end)?;
            let value = u64::from_str_radix(digits, radix).ok()?;
            self.pos = end;
            return Some(Tok::BaseLit(value));
        }
        self.number()
    }

    fn number(&mut self) -> Option<Tok<'a>> {
        let bytes = self.text.as_bytes();
        let start = self.pos;
        let digits = |from: usize| {
            bytes.get(from..).map_or(0, |rest| {
                rest.iter().take_while(|b| b.is_ascii_digit()).count()
            })
        };
        let whole = digits(start);
        let mut end = start + whole;
        if bytes.get(end) == Some(&self.sep.byte()) {
            let fraction = digits(end + 1);
            if fraction == 0 {
                return None;
            }
            end += 1 + fraction;
        }
        let num_text = self.text.get(start..end)?;
        if let Some(&suffix) = bytes.get(end)
            && let Some(scale) = ShorthandScale::from_byte(suffix)
            && !continues_word(bytes, end + 1)
        {
            self.pos = end + 1;
            return Some(Tok::ScaledNum(num_text, scale));
        }
        self.pos = end;
        Some(Tok::Num(num_text))
    }

    fn lex_word(&mut self) -> Option<Tok<'a>> {
        let bytes = self.text.as_bytes();
        let start = self.pos;
        let first_len = word_start_len(bytes, start)?;
        let mut end = start + first_len;
        while let Some(&b) = bytes.get(end) {
            if b.is_ascii_alphanumeric() {
                end += 1;
            } else if b == b'/' && bytes.get(end + 1).is_some_and(u8::is_ascii_alphabetic) {
                // `/` inside a unit name such as `km/h` or `B/s`; never `5km/2`.
                end += 1;
            } else if matches!(bytes.get(end..end + 2), Some([0xC2, 0xB2 | 0xB3])) {
                // `²` (C2 B2) or `³` (C2 B3).
                end += 2;
            } else {
                break;
            }
        }
        self.pos = end;
        self.text.get(start..end).map(Tok::Word)
    }

    fn peek(&mut self) -> Option<Tok<'a>> {
        if self.peeked[0].is_none() {
            self.peeked[0] = Some(self.lex()?);
        }
        self.peeked[0]
    }

    fn peek2(&mut self) -> Option<Tok<'a>> {
        if self.peeked[0].is_none() {
            self.peeked[0] = Some(self.lex()?);
        }
        if self.peeked[1].is_none() {
            self.peeked[1] = Some(self.lex()?);
        }
        self.peeked[1]
    }

    fn next(&mut self) -> Option<Tok<'a>> {
        let tok = self.peek()?;
        self.peeked[0] = self.peeked[1].take();
        Some(tok)
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= MAX_DEPTH).then_some(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn sum(&mut self) -> Option<Quantity> {
        let mut acc = self.product()?;
        loop {
            let subtract = match self.peek()? {
                Tok::Plus => false,
                Tok::Minus => true,
                _ => return Some(acc),
            };
            self.next()?;
            self.has_trigger = true;
            let rhs = self.product()?;
            let rem_px = self.rem_px;
            acc = add_sub(acc, rhs, subtract, rem_px, |v, from, to| {
                self.convert_currency(v, from, to)
            })?;
        }
    }

    fn product(&mut self) -> Option<Quantity> {
        let mut acc = self.unary()?;
        loop {
            let divide = match self.peek()? {
                Tok::Star => false,
                Tok::Slash => true,
                _ => return Some(acc),
            };
            self.next()?;
            self.has_trigger = true;
            let rhs = self.unary()?;
            acc = mul_div(acc, rhs, divide)?;
        }
    }

    fn unary(&mut self) -> Option<Quantity> {
        let negative = match self.peek()? {
            Tok::Minus => true,
            Tok::Plus => false,
            _ => return self.power(),
        };
        self.next()?;
        self.enter()?;
        let inner = self.unary()?;
        self.leave();
        unary_sign(inner, negative)
    }

    fn power(&mut self) -> Option<Quantity> {
        let base = self.postfix()?;
        if self.peek()? != Tok::Caret {
            return Some(base);
        }
        self.next()?;
        self.has_trigger = true;
        self.enter()?;
        let exponent = self.unary()?;
        self.leave();
        power(base, exponent)
    }

    fn postfix(&mut self) -> Option<Quantity> {
        let mut val = self.primary()?;
        loop {
            match self.peek()? {
                Tok::Percent => {
                    let base = val.as_scalar()?;
                    self.next()?;
                    self.has_trigger = true;
                    let v = base / 100.0;
                    if !v.is_finite() {
                        return None;
                    }
                    val = Quantity {
                        v,
                        unit: None,
                        is_bare_percent: true,
                    };
                }
                Tok::Bang => {
                    let base = val.as_scalar()?;
                    self.next()?;
                    self.has_trigger = true;
                    let f = factorial(base)?;
                    val = Quantity::plain(f)?;
                }
                _ => return Some(val),
            }
        }
    }

    fn primary(&mut self) -> Option<Quantity> {
        match self.next()? {
            Tok::Num(text) => {
                let v = parse_number(text, self.sep)?;
                match self.try_trailing_unit(false)? {
                    TrailingUnit::Unit(unit) => Quantity::with_unit(v, unit),
                    TrailingUnit::None => Quantity::plain(v),
                }
            }
            Tok::ScaledNum(text, scale) => {
                let v = parse_number(text, self.sep)?;
                match self.try_trailing_unit(true)? {
                    TrailingUnit::Unit(unit) => Quantity::with_unit(v * scale.factor(), unit),
                    TrailingUnit::None => Quantity::with_unit(v, UnitMatch::UnitOrScale(scale)),
                }
            }
            Tok::CurrencySym(currency) => self.parse_currency_prefix(currency),
            Tok::Word(word) => {
                if self.peek() == Some(Tok::Open)
                    && let Some(func) = lookup_math_fn(word)
                {
                    self.next()?; // `(`
                    self.enter()?;
                    let mut args = [0.0_f64; MAX_FN_ARGS];
                    let mut count = 0_usize;
                    if self.peek()? != Tok::Close {
                        loop {
                            if count >= MAX_FN_ARGS {
                                return None;
                            }
                            let arg = self.sum()?;
                            args[count] = arg.as_scalar()?;
                            count += 1;
                            match self.peek()? {
                                Tok::ArgSep => {
                                    self.next()?;
                                }
                                Tok::Close => break,
                                _ => return None,
                            }
                        }
                    }
                    if self.next()? != Tok::Close {
                        return None;
                    }
                    self.leave();
                    self.has_trigger = true;
                    let out = eval_math_fn(func, &args[..count])?;
                    return Quantity::plain(out);
                }
                let constant = lookup_math_const(word)?;
                Quantity::plain(constant)
            }
            Tok::BaseLit(val) => {
                self.has_trigger = true;
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "calculator arithmetic runs in f64 at 12 significant digits"
                )]
                Quantity::plain(val as f64)
            }
            Tok::Open => self.parse_parenthesized(),
            _ => None,
        }
    }

    fn parse_currency_prefix(&mut self, currency: CurrencyId) -> Option<Quantity> {
        match self.next()? {
            Tok::Num(text) => {
                let v = parse_number(text, self.sep)?;
                Quantity::with_unit(v, UnitMatch::Currency(currency))
            }
            Tok::ScaledNum(text, scale) => {
                let v = parse_number(text, self.sep)? * scale.factor();
                Quantity::with_unit(v, UnitMatch::Currency(currency))
            }
            Tok::Open => {
                self.enter()?;
                let inner = self.sum()?;
                if self.next()? != Tok::Close {
                    return None;
                }
                self.leave();
                let v = inner.as_scalar()?;
                Quantity::with_unit(v, UnitMatch::Currency(currency))
            }
            _ => None,
        }
    }

    fn parse_parenthesized(&mut self) -> Option<Quantity> {
        self.enter()?;
        let inner = self.sum()?;
        if self.next()? != Tok::Close {
            return None;
        }
        self.leave();
        match inner.unit {
            None => match self.try_trailing_unit(false)? {
                TrailingUnit::Unit(unit) => Quantity::with_unit(inner.v, unit),
                TrailingUnit::None => Quantity::plain(inner.v),
            },
            Some(UnitMatch::UnitOrScale(scale)) => match self.try_trailing_unit(true)? {
                TrailingUnit::Unit(unit) => Quantity::with_unit(inner.v * scale.factor(), unit),
                TrailingUnit::None => Quantity::with_unit(inner.v, UnitMatch::UnitOrScale(scale)),
            },
            Some(u) => Quantity::with_unit(inner.v, u),
        }
    }

    /// Reads an optional unit immediately after a number or parenthesized value. Returns
    /// `Some(TrailingUnit::None)` when the next token is not a unit (an operator, end of input,
    /// or a conversion/helper keyword), or `None` (parse failure) when an unknown word follows.
    fn try_trailing_unit(&mut self, after_scale: bool) -> Option<TrailingUnit> {
        let Tok::Word(first) = self.peek()? else {
            return Some(TrailingUnit::None);
        };
        if is_keyword_not_unit(first) {
            return Some(TrailingUnit::None);
        }
        if first.eq_ignore_ascii_case("in") {
            if after_scale {
                // After an attached suffix (`5m in ft`, `300K in f`, `4k in hex`), `in` is the
                // conversion keyword unless followed by an operator or keyword (`4k in to cm`,
                // `4k in + 2 ft`).
                let is_inch = match self.peek2() {
                    Some(
                        Tok::Plus | Tok::Minus | Tok::Star | Tok::Slash | Tok::Close | Tok::ArgSep,
                    ) => true,
                    Some(Tok::Word(next_word)) => is_keyword_not_unit(next_word),
                    _ => false,
                };
                if !is_inch {
                    return Some(TrailingUnit::None);
                }
            } else if let Some(Tok::Word(next_word)) = self.peek2()
                && is_base_target_start(next_word)
            {
                // Right after a bare number, `in` is the conversion word only when a base target
                // follows (`255 in hex`, `255 in base 7`); otherwise it is the inch unit.
                return Some(TrailingUnit::None);
            }
            self.next()?;
            return Some(TrailingUnit::Unit(UnitMatch::One(UnitId::In)));
        }
        if let Some(Tok::Word(second)) = self.peek2()
            && let Some(id) = lookup_two_word_unit(first, second)
        {
            self.next()?;
            self.next()?;
            self.tokens = self.tokens.saturating_sub(1);
            return Some(TrailingUnit::Unit(UnitMatch::One(id)));
        }
        let unit = lookup_unit_or_currency(first, self.rates.is_some())?;
        self.next()?;
        Some(TrailingUnit::Unit(unit))
    }
}

enum BaseTarget {
    Base(Base),
    NotBase,
}

enum TrailingUnit {
    Unit(UnitMatch),
    None,
}

fn is_radix_digit(byte: u8, radix: u32) -> bool {
    match radix {
        2 => matches!(byte, b'0' | b'1'),
        8 => matches!(byte, b'0'..=b'7'),
        16 => byte.is_ascii_hexdigit(),
        _ => false,
    }
}

fn continues_word(bytes: &[u8], pos: usize) -> bool {
    match bytes.get(pos) {
        Some(&b) if b.is_ascii_alphanumeric() => true,
        Some(b'/') => bytes.get(pos + 1).is_some_and(u8::is_ascii_alphabetic),
        Some(0xC2) => matches!(bytes.get(pos + 1), Some(0xB2 | 0xB3)),
        _ => false,
    }
}

fn word_start_len(bytes: &[u8], pos: usize) -> Option<usize> {
    let &b = bytes.get(pos)?;
    if b.is_ascii_alphabetic() {
        return Some(1);
    }
    // `°` (C2 B0), `µ` (C2 B5), `μ` (CE BC), `π` (CF 80), `τ` (CF 84).
    match bytes.get(pos..pos + 2) {
        Some([0xC2, 0xB0 | 0xB5] | [0xCE, 0xBC] | [0xCF, 0x80 | 0x84]) => Some(2),
        _ => None,
    }
}

// The lexer already checked the shape (digits with at most one separator), so the standard parser
// only ever sees plain decimals.
fn parse_number(text: &str, sep: DecimalSeparator) -> Option<f64> {
    match sep {
        DecimalSeparator::Dot => text.parse().ok(),
        DecimalSeparator::Comma => {
            let mut buf = [0_u8; NUMBER_BUF_BYTES];
            match buf.get_mut(..text.len()) {
                Some(dst) => {
                    for (d, &s) in dst.iter_mut().zip(text.as_bytes()) {
                        *d = if s == b',' { b'.' } else { s };
                    }
                    std::str::from_utf8(dst).ok()?.parse().ok()
                }
                None => text.replace(',', ".").parse().ok(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CalcEvalOutcome, DecimalSeparator, RatesEvalCtx, evaluate_with_rates};
    use crate::rates::RatesSnapshot;

    #[test]
    fn missing_rate_in_as_percent_of_returns_rates_missing_not_div_zero() {
        let empty = RatesSnapshot::default();
        let ctx = RatesEvalCtx {
            snap: &empty,
            now_s: 1_795_824_000,
            local_currency: None,
        };
        let res = evaluate_with_rates("5 usd as % of 10 eur", DecimalSeparator::Dot, 16, Some(ctx));
        assert!(matches!(
            res,
            Some(CalcEvalOutcome::RatesMissing(need)) if need.ecb
        ));

        let zero_div =
            evaluate_with_rates("0 usd as % of 0 eur", DecimalSeparator::Dot, 16, Some(ctx));
        assert!(zero_div.is_none());
    }
}
