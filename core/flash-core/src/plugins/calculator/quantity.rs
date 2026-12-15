//! Dimensioned quantities, unit-aware arithmetic, and unit conversions.

use super::units::{Dimension, UnitId, UnitMatch, convert_temperature};
use crate::rates::CurrencyId;

/// An intermediate value during parsing: either a bare number or a dimensioned quantity.
#[derive(Debug, Clone, Copy)]
pub(super) struct Quantity {
    pub(super) v: f64,
    pub(super) unit: Option<UnitMatch>,
    /// True for a single postfix-`%` factor (`10%`) with no surrounding operator: as the right
    /// operand of `+` or `-` it applies relatively to the left side (`50 + 10%`, `5 km + 10%`).
    pub(super) is_bare_percent: bool,
}

/// Final unit state of a quantity once ambiguity has been ruled out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResolvedUnit {
    Unitless,
    Unit(UnitId),
    Currency(CurrencyId),
}

/// A resolved pair of compatible units or currencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResolvedPair {
    Units(UnitId, UnitId),
    Currencies(CurrencyId, CurrencyId),
}

impl Quantity {
    pub(super) fn plain(v: f64) -> Option<Self> {
        v.is_finite().then_some(Self {
            v,
            unit: None,
            is_bare_percent: false,
        })
    }

    pub(super) fn with_unit(v: f64, unit: UnitMatch) -> Option<Self> {
        v.is_finite().then_some(Self {
            v,
            unit: Some(unit),
            is_bare_percent: false,
        })
    }

    /// Resolves the final `(value, unit)` when no further conversion target or unit operand
    /// constrains the quantity: an attached shorthand suffix (`4k`, `1.5m`, `2.5b`, `2t`) settles
    /// to its scaled unitless value.
    pub(super) fn resolve_final(self) -> Option<(f64, ResolvedUnit)> {
        match self.unit {
            None => self
                .v
                .is_finite()
                .then_some((self.v, ResolvedUnit::Unitless)),
            Some(UnitMatch::One(id)) => self
                .v
                .is_finite()
                .then_some((self.v, ResolvedUnit::Unit(id))),
            Some(UnitMatch::Currency(id)) => self
                .v
                .is_finite()
                .then_some((self.v, ResolvedUnit::Currency(id))),
            Some(UnitMatch::UnitOrScale(scale)) => {
                let v = self.v * scale.factor();
                v.is_finite().then_some((v, ResolvedUnit::Unitless))
            }
            Some(UnitMatch::Ambiguous(_, _) | UnitMatch::UnitOrCurrency(_, _)) => None,
        }
    }

    /// Returns the unitless scalar value if this quantity is plain or an attached shorthand
    /// multiplier (`4k`), returning `None` for dimensioned quantities.
    pub(super) fn as_scalar(self) -> Option<f64> {
        match self.unit {
            None => self.v.is_finite().then_some(self.v),
            Some(UnitMatch::UnitOrScale(scale)) => {
                let v = self.v * scale.factor();
                v.is_finite().then_some(v)
            }
            Some(_) => None,
        }
    }
}

fn is_temperature(unit: Option<UnitMatch>) -> bool {
    matches!(
        unit,
        Some(UnitMatch::One(id)) if id.dimension() == Dimension::Temperature
    )
}

/// Resolves a pair of unit/currency matches so both share one dimension, returning `None` if
/// incompatible or still ambiguous (such as `2 pt in pt` or `2 cup + 1 cup`).
pub(super) fn resolve_pair(a: UnitMatch, b: UnitMatch) -> Option<ResolvedPair> {
    match (a, b) {
        (UnitMatch::One(u1), UnitMatch::One(u2) | UnitMatch::UnitOrCurrency(u2, _))
        | (UnitMatch::UnitOrCurrency(u1, _), UnitMatch::One(u2)) => {
            (u1.dimension() == u2.dimension()).then_some(ResolvedPair::Units(u1, u2))
        }
        (UnitMatch::UnitOrScale(s1), UnitMatch::One(u2) | UnitMatch::UnitOrCurrency(u2, _)) => {
            let u1 = s1.unit();
            (u1.dimension() == u2.dimension()).then_some(ResolvedPair::Units(u1, u2))
        }
        (UnitMatch::One(u1) | UnitMatch::UnitOrCurrency(u1, _), UnitMatch::UnitOrScale(s2)) => {
            let u2 = s2.unit();
            (u1.dimension() == u2.dimension()).then_some(ResolvedPair::Units(u1, u2))
        }
        (UnitMatch::Currency(c1), UnitMatch::Currency(c2) | UnitMatch::UnitOrCurrency(_, c2))
        | (UnitMatch::UnitOrCurrency(_, c1), UnitMatch::Currency(c2)) => {
            Some(ResolvedPair::Currencies(c1, c2))
        }
        (UnitMatch::Ambiguous(a1, a2), b_match) => {
            let u2 = match b_match {
                UnitMatch::One(u) | UnitMatch::UnitOrCurrency(u, _) => u,
                UnitMatch::UnitOrScale(s) => s.unit(),
                _ => return None,
            };
            if a1.dimension() == u2.dimension() {
                Some(ResolvedPair::Units(a1, u2))
            } else if a2.dimension() == u2.dimension() {
                Some(ResolvedPair::Units(a2, u2))
            } else {
                None
            }
        }
        (a_match, UnitMatch::Ambiguous(b1, b2)) => {
            let u1 = match a_match {
                UnitMatch::One(u) | UnitMatch::UnitOrCurrency(u, _) => u,
                UnitMatch::UnitOrScale(s) => s.unit(),
                _ => return None,
            };
            if u1.dimension() == b1.dimension() {
                Some(ResolvedPair::Units(u1, b1))
            } else if u1.dimension() == b2.dimension() {
                Some(ResolvedPair::Units(u1, b2))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Converts `value` from `from` to `to` (already known to share a dimension).
pub(super) fn convert_value(value: f64, from: UnitId, to: UnitId, rem_px: u32) -> Option<f64> {
    if from == to {
        return value.is_finite().then_some(value);
    }
    if from.dimension() == Dimension::Temperature {
        return convert_temperature(value, from, to);
    }
    let ratio = from.factor(rem_px) / to.factor(rem_px);
    let out = value * ratio;
    out.is_finite().then_some(out)
}

/// Adds or subtracts two quantities. Quantities of one dimension convert the right operand into
/// the left operand's unit or currency; a bare percent on the right applies relatively.
pub(super) fn add_sub(
    lhs: Quantity,
    rhs: Quantity,
    subtract: bool,
    rem_px: u32,
    mut convert_ccy: impl FnMut(f64, CurrencyId, CurrencyId) -> Option<f64>,
) -> Option<Quantity> {
    if is_temperature(lhs.unit) || is_temperature(rhs.unit) {
        return None;
    }
    match (lhs.unit, rhs.unit) {
        (None, None) => {
            let v = match (rhs.is_bare_percent, subtract) {
                (true, false) => lhs.v * (1.0 + rhs.v),
                (true, true) => lhs.v * (1.0 - rhs.v),
                (false, false) => lhs.v + rhs.v,
                (false, true) => lhs.v - rhs.v,
            };
            Quantity::plain(v)
        }
        (Some(UnitMatch::UnitOrScale(s)), None) => {
            if rhs.is_bare_percent {
                if s.unit().dimension() == Dimension::Temperature {
                    let base = lhs.v * s.factor();
                    let v = if subtract {
                        base * (1.0 - rhs.v)
                    } else {
                        base * (1.0 + rhs.v)
                    };
                    Quantity::plain(v)
                } else {
                    let v = if subtract {
                        lhs.v * (1.0 - rhs.v)
                    } else {
                        lhs.v * (1.0 + rhs.v)
                    };
                    Quantity::with_unit(v, UnitMatch::UnitOrScale(s))
                }
            } else {
                let l = lhs.v * s.factor();
                let v = if subtract { l - rhs.v } else { l + rhs.v };
                Quantity::plain(v)
            }
        }
        (None, Some(UnitMatch::UnitOrScale(s))) => {
            let r = rhs.v * s.factor();
            let v = if subtract { lhs.v - r } else { lhs.v + r };
            Quantity::plain(v)
        }
        (Some(u), None) if rhs.is_bare_percent => {
            let v = if subtract {
                lhs.v * (1.0 - rhs.v)
            } else {
                lhs.v * (1.0 + rhs.v)
            };
            Quantity::with_unit(v, u)
        }
        (Some(UnitMatch::UnitOrScale(s1)), Some(UnitMatch::UnitOrScale(s2))) => {
            if s1 == s2 && s1.unit().dimension() != Dimension::Temperature {
                let v = if subtract {
                    lhs.v - rhs.v
                } else {
                    lhs.v + rhs.v
                };
                Quantity::with_unit(v, UnitMatch::UnitOrScale(s1))
            } else {
                let l = lhs.v * s1.factor();
                let r = rhs.v * s2.factor();
                let v = if subtract { l - r } else { l + r };
                Quantity::plain(v)
            }
        }
        (Some(u1), Some(u2)) => {
            if let Some(pair) = resolve_pair(u1, u2) {
                match pair {
                    ResolvedPair::Units(id1, id2) => {
                        let rhs_in_lhs = convert_value(rhs.v, id2, id1, rem_px)?;
                        let v = if subtract {
                            lhs.v - rhs_in_lhs
                        } else {
                            lhs.v + rhs_in_lhs
                        };
                        Quantity::with_unit(v, UnitMatch::One(id1))
                    }
                    ResolvedPair::Currencies(c1, c2) => {
                        let rhs_in_lhs = convert_ccy(rhs.v, c2, c1)?;
                        let v = if subtract {
                            lhs.v - rhs_in_lhs
                        } else {
                            lhs.v + rhs_in_lhs
                        };
                        Quantity::with_unit(v, UnitMatch::Currency(c1))
                    }
                }
            } else if u1 == u2 {
                // Both carry the same ambiguous unit (e.g. `2 pt + 1 pt`, `2 cup + 1 cup`):
                // preserve ambiguity so a trailing conversion target can still resolve it, while a
                // bare sum is rejected.
                let v = if subtract {
                    lhs.v - rhs.v
                } else {
                    lhs.v + rhs.v
                };
                Quantity::with_unit(v, u1)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Multiplies or divides two quantities: allows `quantity * number`, `number * quantity`, and
/// `quantity / number`; rejects `quantity * quantity`, `quantity / quantity`, `number / quantity`,
/// and any operation on temperature.
pub(super) fn mul_div(lhs: Quantity, rhs: Quantity, divide: bool) -> Option<Quantity> {
    if is_temperature(lhs.unit) || is_temperature(rhs.unit) {
        return None;
    }
    match (lhs.unit, rhs.unit, divide) {
        (None, None, false) => Quantity::plain(lhs.v * rhs.v),
        (None, None, true) => Quantity::plain(lhs.v / rhs.v),
        (Some(UnitMatch::UnitOrScale(s)), None, false)
        | (None, Some(UnitMatch::UnitOrScale(s)), false) => {
            if s.unit().dimension() == Dimension::Temperature {
                Quantity::plain(lhs.v * rhs.v * s.factor())
            } else {
                Quantity::with_unit(lhs.v * rhs.v, UnitMatch::UnitOrScale(s))
            }
        }
        (Some(UnitMatch::UnitOrScale(s)), None, true) => {
            if s.unit().dimension() == Dimension::Temperature {
                Quantity::plain((lhs.v * s.factor()) / rhs.v)
            } else {
                Quantity::with_unit(lhs.v / rhs.v, UnitMatch::UnitOrScale(s))
            }
        }
        (None, Some(UnitMatch::UnitOrScale(s)), true) => {
            Quantity::plain(lhs.v / (rhs.v * s.factor()))
        }
        (Some(UnitMatch::UnitOrScale(s1)), Some(UnitMatch::UnitOrScale(s2)), false) => {
            Quantity::plain((lhs.v * s1.factor()) * (rhs.v * s2.factor()))
        }
        (Some(UnitMatch::UnitOrScale(s1)), Some(UnitMatch::UnitOrScale(s2)), true) => {
            Quantity::plain((lhs.v * s1.factor()) / (rhs.v * s2.factor()))
        }
        (Some(u), Some(UnitMatch::UnitOrScale(s)), false) => {
            Quantity::with_unit(lhs.v * (rhs.v * s.factor()), u)
        }
        (Some(UnitMatch::UnitOrScale(s)), Some(u), false) => {
            Quantity::with_unit((lhs.v * s.factor()) * rhs.v, u)
        }
        (Some(u), Some(UnitMatch::UnitOrScale(s)), true) => {
            Quantity::with_unit(lhs.v / (rhs.v * s.factor()), u)
        }
        (Some(u), None, false) | (None, Some(u), false) => Quantity::with_unit(lhs.v * rhs.v, u),
        (Some(u), None, true) => Quantity::with_unit(lhs.v / rhs.v, u),
        _ => None,
    }
}

/// Unary `+` or `-` on a quantity (allowed on temperatures so `-40 c in f` works).
pub(super) fn unary_sign(inner: Quantity, negative: bool) -> Option<Quantity> {
    let v = if negative { -inner.v } else { inner.v };
    match inner.unit {
        Some(u) => Quantity::with_unit(v, u),
        None => Quantity::plain(v),
    }
}

/// Exponentiation: only plain unitless numbers (including shorthand multipliers) are allowed.
pub(super) fn power(base: Quantity, exponent: Quantity) -> Option<Quantity> {
    let b = base.as_scalar()?;
    let e = exponent.as_scalar()?;
    Quantity::plain(b.powf(e))
}

/// Result of converting a dimensioned quantity to a unit or currency target.
pub(super) enum ConvertedTarget {
    Unit(f64, UnitId),
    Currency(f64, CurrencyId),
}

/// Converts a dimensioned quantity to `target`.
pub(super) fn convert_to_target(
    qty: Quantity,
    target: UnitMatch,
    rem_px: u32,
    mut convert_ccy: impl FnMut(f64, CurrencyId, CurrencyId) -> Option<f64>,
) -> Option<ConvertedTarget> {
    let from_match = qty.unit?;
    match resolve_pair(from_match, target)? {
        ResolvedPair::Units(from, to) => {
            let value = convert_value(qty.v, from, to, rem_px)?;
            Some(ConvertedTarget::Unit(value, to))
        }
        ResolvedPair::Currencies(from, to) => {
            let value = convert_ccy(qty.v, from, to)?;
            Some(ConvertedTarget::Currency(value, to))
        }
    }
}
