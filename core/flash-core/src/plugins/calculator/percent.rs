//! Percent helper expressions: `P% of X`, `P% off X`, `P% on X`, and `X as % of Y`.

use super::quantity::{Quantity, ResolvedPair, ResolvedUnit, convert_value, resolve_pair};
use super::units::{Dimension, UnitMatch};
use crate::rates::CurrencyId;

/// The keyword following `P%` in `P% of|off|on X`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PercentOp {
    Of,
    Off,
    On,
}

/// Resolves `of`, `off`, or `on` (ASCII case-insensitive).
pub(super) fn lookup_percent_op(word: &str) -> Option<PercentOp> {
    match word.len() {
        2 => {
            if word.eq_ignore_ascii_case("of") {
                Some(PercentOp::Of)
            } else if word.eq_ignore_ascii_case("on") {
                Some(PercentOp::On)
            } else {
                None
            }
        }
        3 => word.eq_ignore_ascii_case("off").then_some(PercentOp::Off),
        _ => None,
    }
}

/// Applies `P% of|off|on X`, where `ratio` is `P / 100.0`. Units and currencies on `rhs` carry
/// through except temperature and unresolved ambiguous units.
pub(super) fn apply_percent_op(
    op: PercentOp,
    ratio: f64,
    rhs: Quantity,
) -> Option<(f64, ResolvedUnit)> {
    let (base, unit) = rhs.resolve_final()?;
    if matches!(unit, ResolvedUnit::Unit(id) if id.dimension() == Dimension::Temperature) {
        return None;
    }
    let scale = match op {
        PercentOp::Of => ratio,
        PercentOp::Off => 1.0 - ratio,
        PercentOp::On => 1.0 + ratio,
    };
    let value = base * scale;
    value.is_finite().then_some((value, unit))
}

/// Computes `X as % of Y` as a percentage value (`(X / Y) * 100.0`). Both operands must be
/// unitless or share one non-temperature dimension.
pub(super) fn as_percent_of(
    lhs: Quantity,
    rhs: Quantity,
    rem_px: u32,
    mut convert_ccy: impl FnMut(f64, CurrencyId, CurrencyId) -> Option<f64>,
) -> Option<f64> {
    let pct = match (lhs.unit, rhs.unit) {
        (None | Some(UnitMatch::UnitOrScale(_)), None | Some(UnitMatch::UnitOrScale(_))) => {
            let l = lhs.as_scalar()?;
            let r = rhs.as_scalar()?;
            (l / r) * 100.0
        }
        (Some(u1), Some(u2)) => match resolve_pair(u1, u2)? {
            ResolvedPair::Units(id1, id2) => {
                if id1.dimension() == Dimension::Temperature {
                    return None;
                }
                let rhs_in_lhs = convert_value(rhs.v, id2, id1, rem_px)?;
                (lhs.v / rhs_in_lhs) * 100.0
            }
            ResolvedPair::Currencies(c1, c2) => {
                let rhs_in_lhs = convert_ccy(rhs.v, c2, c1)?;
                (lhs.v / rhs_in_lhs) * 100.0
            }
        },
        _ => return None,
    };
    pct.is_finite().then_some(pct)
}
