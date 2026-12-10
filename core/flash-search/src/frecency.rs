//! Frecency math: pure, no clock, no I/O.
//!
//! A stamp encodes a decayed score without a reference time: the score at `now` is
//! `exp(LAMBDA * (stamp - now))`. Decay moves every stamp's score by the same factor, so a higher
//! stamp means a higher score at any `now`, and ranking compares stamps directly without reading
//! a clock at query time. Query picks use the same stamps.

/// Half-life of one use, in days.
pub const HALF_LIFE_DAYS: f64 = 30.0;
/// Decay rate per day: one use halves every [`HALF_LIFE_DAYS`].
pub const LAMBDA: f64 = std::f64::consts::LN_2 / HALF_LIFE_DAYS;
/// A row whose stamp is this many days behind `now` is worth less than 2^-10 of one use and is
/// pruned at start-up.
pub const PRUNE_AFTER_DAYS: f64 = 300.0;

/// The stamp after one more use of weight 1 at `now_days` (days since the Unix epoch).
///
/// A first use gives `now_days` (ln 1 / λ = 0). Otherwise the two scores are added in the stamp
/// domain with a log-sum-exp around the larger stamp, so the exponent is never positive and finite
/// inputs never overflow to inf or NaN, however far apart they are.
#[must_use]
pub fn bump(stamp: Option<f64>, now_days: f64) -> f64 {
    match stamp {
        None => now_days,
        Some(old) => {
            let high = old.max(now_days);
            let gap = (old - now_days).abs();
            high + (-LAMBDA * gap).exp().ln_1p() / LAMBDA
        }
    }
}

/// True when a row is old enough to prune at start-up.
#[must_use]
pub fn is_expired(stamp: f64, now_days: f64) -> bool {
    stamp < now_days - PRUNE_AFTER_DAYS
}

#[cfg(test)]
mod tests {
    use super::{HALF_LIFE_DAYS, LAMBDA, PRUNE_AFTER_DAYS, bump, is_expired};

    fn value(stamp: f64, now_days: f64) -> f64 {
        (LAMBDA * (stamp - now_days)).exp()
    }

    const T: f64 = 20_417.0;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn first_use_is_now() {
        assert!(close(bump(None, T), T));
        assert!(close(value(T, T), 1.0));
    }

    #[test]
    fn two_uses_at_once_add_one_half_life() {
        let twice = bump(Some(bump(None, T)), T);
        assert!(close(twice, T + HALF_LIFE_DAYS), "{twice}");
        assert!(close(value(twice, T), 2.0));
    }

    #[test]
    fn value_halves_after_thirty_days() {
        let s = bump(None, T);
        assert!(close(value(s, T + 30.0), 0.5));
        assert!(close(value(s, T + 60.0), 0.25));
    }

    #[test]
    fn bump_order_does_not_matter() {
        // A use at T then one at T + 10 equals a use at T + 10 folded into one at T.
        let forward = bump(Some(bump(None, T)), T + 10.0);
        let backward = bump(Some(bump(None, T + 10.0)), T);
        assert!(close(forward, backward), "{forward} vs {backward}");
        let s = bump(None, T);
        assert!(close(value(forward, T + 10.0), value(s, T + 10.0) + 1.0));
    }

    #[test]
    fn far_apart_stamps_stay_finite() {
        for (old, now) in [
            (T, T + 10_000.0),
            (T + 10_000.0, T),
            (-1e6, 1e6),
            (1e6, -1e6),
        ] {
            let s = bump(Some(old), now);
            assert!(s.is_finite(), "{old} {now} -> {s}");
            assert!(s >= old.max(now));
        }
    }

    #[test]
    fn expiry_boundary_at_three_hundred_days() {
        let now = T + PRUNE_AFTER_DAYS;
        assert!(!is_expired(T, now));
        assert!(is_expired(T - 1e-6, now));
        assert!(!is_expired(T + 1e-6, now));
        assert!(value(T, now) < 2f64.powi(-9));
    }
}
