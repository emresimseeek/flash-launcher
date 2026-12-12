//! Scientific math functions, constants, and factorial for the calculator.

/// Built-in math functions callable as `name(arg1, ...)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MathFn {
    Sqrt,
    Cbrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Ln,
    Log,
    Log2,
    Log10,
    Exp,
    Deg,
    Rad,
    Pow,
    Mod,
    Min,
    Max,
    Sum,
    Avg,
}

/// Maximum arguments accepted by a single variadic math function call.
pub(super) const MAX_FN_ARGS: usize = 32;

/// Resolves a case-insensitive math function name.
#[must_use]
pub(super) fn lookup_math_fn(name: &str) -> Option<MathFn> {
    if name.len() > 5 || !name.is_ascii() {
        return None;
    }
    let mut buf = [0_u8; 5];
    for (dst, &src) in buf.iter_mut().zip(name.as_bytes()) {
        *dst = src.to_ascii_lowercase();
    }
    match &buf[..name.len()] {
        b"sqrt" => Some(MathFn::Sqrt),
        b"cbrt" => Some(MathFn::Cbrt),
        b"abs" => Some(MathFn::Abs),
        b"floor" => Some(MathFn::Floor),
        b"ceil" => Some(MathFn::Ceil),
        b"round" => Some(MathFn::Round),
        b"sin" => Some(MathFn::Sin),
        b"cos" => Some(MathFn::Cos),
        b"tan" => Some(MathFn::Tan),
        b"asin" => Some(MathFn::Asin),
        b"acos" => Some(MathFn::Acos),
        b"atan" => Some(MathFn::Atan),
        b"ln" => Some(MathFn::Ln),
        b"log" => Some(MathFn::Log),
        b"log2" => Some(MathFn::Log2),
        b"log10" => Some(MathFn::Log10),
        b"exp" => Some(MathFn::Exp),
        b"deg" => Some(MathFn::Deg),
        b"rad" => Some(MathFn::Rad),
        b"pow" => Some(MathFn::Pow),
        b"mod" => Some(MathFn::Mod),
        b"min" => Some(MathFn::Min),
        b"max" => Some(MathFn::Max),
        b"sum" => Some(MathFn::Sum),
        b"avg" | b"mean" => Some(MathFn::Avg),
        _ => None,
    }
}

/// Resolves a mathematical constant (`pi`, `π`, `tau`, `τ`, `e`).
#[must_use]
pub(super) fn lookup_math_const(name: &str) -> Option<f64> {
    if name == "π" || name.eq_ignore_ascii_case("pi") {
        Some(std::f64::consts::PI)
    } else if name == "τ" || name.eq_ignore_ascii_case("tau") {
        Some(std::f64::consts::TAU)
    } else if name.eq_ignore_ascii_case("e") {
        Some(std::f64::consts::E)
    } else {
        None
    }
}

/// Evaluates `func` on unitless finite `args`; returns `None` on arity mismatch or non-finite result.
#[must_use]
pub(super) fn eval_math_fn(func: MathFn, args: &[f64]) -> Option<f64> {
    let val = match func {
        MathFn::Log
        | MathFn::Pow
        | MathFn::Mod
        | MathFn::Min
        | MathFn::Max
        | MathFn::Sum
        | MathFn::Avg => eval_multi_fn(func, args)?,
        _ => {
            let [x] = *args else { return None };
            eval_unary_fn(func, x)?
        }
    };
    val.is_finite().then_some(val)
}

fn eval_unary_fn(func: MathFn, x: f64) -> Option<f64> {
    match func {
        MathFn::Sqrt => (x >= 0.0).then(|| x.sqrt()),
        MathFn::Cbrt => Some(x.cbrt()),
        MathFn::Abs => Some(x.abs()),
        MathFn::Floor => Some(x.floor()),
        MathFn::Ceil => Some(x.ceil()),
        MathFn::Round => Some(x.round()),
        MathFn::Sin => Some(snap_near_zero(x.sin())),
        MathFn::Cos => Some(snap_near_zero(x.cos())),
        MathFn::Tan => {
            let c = x.cos();
            (c.abs() >= 1e-15).then(|| snap_near_zero(x.sin() / c))
        }
        MathFn::Asin => Some(x.asin()),
        MathFn::Acos => Some(x.acos()),
        MathFn::Atan => Some(x.atan()),
        MathFn::Ln => (x > 0.0).then(|| x.ln()),
        MathFn::Log2 => (x > 0.0).then(|| x.log2()),
        MathFn::Log10 => (x > 0.0).then(|| x.log10()),
        MathFn::Exp => Some(x.exp()),
        MathFn::Deg => Some(x.to_degrees()),
        MathFn::Rad => Some(x.to_radians()),
        MathFn::Log
        | MathFn::Pow
        | MathFn::Mod
        | MathFn::Min
        | MathFn::Max
        | MathFn::Sum
        | MathFn::Avg => None,
    }
}

fn eval_multi_fn(func: MathFn, args: &[f64]) -> Option<f64> {
    match func {
        MathFn::Log => match *args {
            [x] => (x > 0.0).then(|| x.log10()),
            [x, base] => {
                (x > 0.0 && base > 0.0 && (base - 1.0).abs() > f64::EPSILON).then(|| x.log(base))
            }
            _ => None,
        },
        MathFn::Pow => {
            let [base, exp] = *args else { return None };
            Some(base.powf(exp))
        }
        MathFn::Mod => {
            let [a, b] = *args else { return None };
            (b != 0.0).then(|| a.rem_euclid(b))
        }
        MathFn::Min => args.iter().copied().reduce(f64::min),
        MathFn::Max => args.iter().copied().reduce(f64::max),
        MathFn::Sum => (!args.is_empty()).then(|| args.iter().copied().sum()),
        MathFn::Avg => {
            if args.is_empty() {
                return None;
            }
            #[expect(
                clippy::cast_precision_loss,
                reason = "MAX_FN_ARGS is 32, exact in f64"
            )]
            let count = args.len() as f64;
            Some(args.iter().copied().sum::<f64>() / count)
        }
        _ => None,
    }
}

/// Evaluates `n!` for exact non-negative integers `0..=170`.
#[must_use]
pub(super) fn factorial(v: f64) -> Option<f64> {
    if !v.is_finite() || v < 0.0 || v > 170.0 || v.fract() != 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "v is checked to be an exact integer in 0..=170"
    )]
    let n = v as u32;
    let mut acc = 1.0_f64;
    for k in 2..=n {
        acc *= f64::from(k);
    }
    acc.is_finite().then_some(acc)
}

/// Cleans floating-point dust around exact trig zeroes (e.g. `sin(pi)` -> `0`).
fn snap_near_zero(v: f64) -> f64 {
    if v.abs() < 1e-14 { 0.0 } else { v }
}

/// Allocation-free precheck for letter/Greek-led scientific expressions (`sqrt(...)`, `pi * 2`, `π`).
#[must_use]
pub(super) fn starts_with_math_lead(trimmed: &[u8]) -> bool {
    // Greek `π` (CF 80) or `τ` (CF 84) followed by operator or whitespace.
    if matches!(trimmed.get(..2), Some([0xCF, 0x80 | 0x84])) {
        return trimmed.len() > 2;
    }
    let word_len = trimmed
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    if word_len == 0 || word_len > 5 {
        return false;
    }
    let Ok(word) = std::str::from_utf8(&trimmed[..word_len]) else {
        return false;
    };
    let rest = &trimmed[word_len..];
    let after_ws = rest
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t'))
        .map_or(&[][..], |i| &rest[i..]);
    if after_ws.first() == Some(&b'(') && lookup_math_fn(word).is_some() {
        return true;
    }
    if lookup_math_const(word).is_some() {
        return matches!(
            after_ws.first(),
            Some(b'+' | b'-' | b'*' | b'/' | b'^' | b'%' | b'!' | b'x' | b'X' | 0xC3)
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::super::{DecimalSeparator, evaluate, precheck};

    #[test]
    fn scientific_functions_and_constants_evaluate() {
        assert_eq!(
            evaluate("sqrt(16)", DecimalSeparator::Dot).unwrap().copy,
            "4"
        );
        assert_eq!(
            evaluate("sqrt(3^2 + 4^2)", DecimalSeparator::Dot)
                .unwrap()
                .copy,
            "5"
        );
        assert_eq!(
            evaluate("sin(pi / 2)", DecimalSeparator::Dot).unwrap().copy,
            "1"
        );
        assert_eq!(evaluate("cos(0)", DecimalSeparator::Dot).unwrap().copy, "1");
        assert_eq!(
            evaluate("sin(pi)", DecimalSeparator::Dot).unwrap().copy,
            "0"
        );
        assert_eq!(
            evaluate("log10(1000)", DecimalSeparator::Dot).unwrap().copy,
            "3"
        );
        assert_eq!(
            evaluate("log(8, 2)", DecimalSeparator::Dot).unwrap().copy,
            "3"
        );
        assert_eq!(
            evaluate("ln(e^3)", DecimalSeparator::Dot).unwrap().copy,
            "3"
        );
        assert_eq!(
            evaluate("abs(-42.5)", DecimalSeparator::Dot).unwrap().copy,
            "42.5"
        );
        assert_eq!(
            evaluate("sum(10, 20, 30)", DecimalSeparator::Dot)
                .unwrap()
                .copy,
            "60"
        );
        assert_eq!(
            evaluate("avg(10, 20, 30)", DecimalSeparator::Dot)
                .unwrap()
                .copy,
            "20"
        );
        assert_eq!(
            evaluate("min(9, 2, 7)", DecimalSeparator::Dot)
                .unwrap()
                .copy,
            "2"
        );
        assert_eq!(
            evaluate("max(9, 2, 7)", DecimalSeparator::Dot)
                .unwrap()
                .copy,
            "9"
        );
        assert_eq!(evaluate("5!", DecimalSeparator::Dot).unwrap().copy, "120");
        assert_eq!(evaluate("0!", DecimalSeparator::Dot).unwrap().copy, "1");
        assert_eq!(
            evaluate("min(1,5; 2,5)", DecimalSeparator::Comma)
                .unwrap()
                .copy,
            "1,5"
        );
        assert_eq!(
            evaluate("avg(1,5, 2,5)", DecimalSeparator::Comma)
                .unwrap()
                .copy,
            "2"
        );
    }

    #[test]
    fn bare_words_and_constants_never_false_positive() {
        for word in [
            "e",
            "pi",
            "tau",
            "sin",
            "log",
            "max",
            "mail",
            "safari",
            "1password",
        ] {
            assert!(
                !precheck(word, DecimalSeparator::Dot),
                "precheck rejected {word}"
            );
            assert!(
                evaluate(word, DecimalSeparator::Dot).is_none(),
                "evaluate rejected {word}"
            );
        }
        assert!(evaluate("171!", DecimalSeparator::Dot).is_none());
        assert!(evaluate("(-3)!", DecimalSeparator::Dot).is_none());
        assert!(evaluate("sqrt(-1)", DecimalSeparator::Dot).is_none());
    }
}
