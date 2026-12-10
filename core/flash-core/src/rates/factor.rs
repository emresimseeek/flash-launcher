//! Rate lookup and source selection rules for currency and crypto conversions.

use crate::clock::CivilDate;

use super::coins::CoinId;
use super::currencies::{CurrencyId, EUR_FIAT_ID, FiatId};
use super::fresh::{is_crypto_fresh, is_crypto_showable};
use super::store::{EcbTable, FrankfurterTable, RatesSnapshot, SourceState};

/// Source flags for a background fetch request (`RatesNeed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RatesNeed {
    /// Fetch or refresh the ECB daily table.
    pub ecb: bool,
    /// Fetch or refresh the Frankfurter fiat table.
    pub frankfurter: bool,
    /// Fetch or refresh one `CoinGecko` `(coin, target)` quote.
    pub crypto: Option<(CoinId, CurrencyId)>,
    /// Fetch or refresh the public IPv4 and IPv6 addresses.
    pub public_ip: bool,
}

impl RatesNeed {
    /// Whether no source is needed.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.ecb && !self.frankfurter && self.crypto.is_none() && !self.public_ip
    }

    /// Merges `other` into `self` (latest crypto pair wins if both are set).
    pub fn merge(&mut self, other: Self) {
        self.ecb |= other.ecb;
        self.frankfurter |= other.frankfurter;
        if other.crypto.is_some() {
            self.crypto = other.crypto;
        }
        self.public_ip |= other.public_ip;
    }
}

/// Source attribution for a resolved conversion rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateSource {
    /// ECB direct rate (one leg is EUR).
    EcbDirect(CivilDate),
    /// ECB cross rate through EUR (neither leg is EUR).
    EcbViaEur(CivilDate),
    /// Frankfurter rate (date is the older of the two legs' dates).
    Frankfurter(CivilDate),
    /// `CoinGecko` crypto quote (`last_updated_at` Unix seconds; no source label shown).
    CoinGecko(i64),
    /// Same-currency identity (no rate needed).
    Identity,
}

/// Outcome of looking up a conversion factor from `from` to `to` in a [`RatesSnapshot`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateLookup {
    /// Rate is available right now (plus an optional background refresh `need` if stale).
    Ready {
        /// Multiplicative factor: `amount_in_to = amount_in_from * factor`.
        factor: f64,
        /// Attribution & date/age metadata.
        source: RateSource,
        /// Optional background refresh needed while showing the stale cached rate.
        refresh: RatesNeed,
    },
    /// Rate is missing; `need` names the source(s) to fetch.
    Missing(RatesNeed),
    /// Pair is not supported (e.g. a fiat target `CoinGecko` does not quote).
    Unsupported,
}

/// Looks up the conversion factor `from -> to` in `snap` at `now_s` (Unix seconds).
#[must_use]
pub fn lookup_rate(
    from: CurrencyId,
    to: CurrencyId,
    snap: &RatesSnapshot,
    now_s: i64,
) -> RateLookup {
    if from == to {
        return RateLookup::Ready {
            factor: 1.0,
            source: RateSource::Identity,
            refresh: RatesNeed::default(),
        };
    }
    match (from, to) {
        (CurrencyId::Fiat(a), CurrencyId::Fiat(b)) => lookup_fiat(a, b, snap, now_s),
        (CurrencyId::Coin(coin), target) => lookup_coin_to_target(coin, target, snap, now_s),
        (CurrencyId::Fiat(fiat), CurrencyId::Coin(coin)) => {
            lookup_fiat_to_coin(fiat, coin, snap, now_s)
        }
    }
}

fn lookup_fiat(a: FiatId, b: FiatId, snap: &RatesSnapshot, now_s: i64) -> RateLookup {
    let ecb_pair = snap
        .ecb
        .as_ref()
        .and_then(|t| Some((t, t.rate_for(a)?, t.rate_for(b)?)));
    let ff_pair = snap
        .frankfurter
        .as_ref()
        .and_then(|t| Some((t, t.rate_for(a)?, t.rate_for(b)?)));

    let ecb_due = snap.ecb.as_ref().is_none_or(|t| now_s >= t.next_due);
    let ecb_failed = matches!(snap.ecb_state, SourceState::Failed { .. });

    match (ecb_pair, ff_pair) {
        (Some((ecb, ra, rb)), Some((ff, (fa, da), (fb, db)))) if ecb_due && ecb_failed => {
            // When ECB refresh failed while due, prefer whichever table has the newer date (ECB on tie).
            let ff_date = super::fresh::min_date(da, db);
            let mut refresh = RatesNeed {
                ecb: true,
                frankfurter: now_s >= ff.next_due,
                ..RatesNeed::default()
            };
            let _ = &mut refresh;
            if super::fresh::date_key(ff_date) > super::fresh::date_key(ecb.date) {
                RateLookup::Ready {
                    factor: fb / fa,
                    source: RateSource::Frankfurter(ff_date),
                    refresh,
                }
            } else {
                RateLookup::Ready {
                    factor: rb / ra,
                    source: ecb_source_kind(a, b, ecb),
                    refresh,
                }
            }
        }
        (Some((ecb, ra, rb)), _) => {
            let mut refresh = RatesNeed::default();
            if now_s >= ecb.next_due {
                refresh.ecb = true;
            }
            RateLookup::Ready {
                factor: rb / ra,
                source: ecb_source_kind(a, b, ecb),
                refresh,
            }
        }
        (None, Some((ff, (fa, da), (fb, db)))) => {
            let mut refresh = RatesNeed::default();
            if now_s >= ff.next_due {
                refresh.frankfurter = true;
            }
            RateLookup::Ready {
                factor: fb / fa,
                source: RateSource::Frankfurter(super::fresh::min_date(da, db)),
                refresh,
            }
        }
        (None, None) => {
            let mut need = RatesNeed::default();
            if snap.ecb.is_none() {
                need.ecb = true;
            } else {
                // ECB is loaded and does not cover at least one of the two codes: ask Frankfurter.
                need.frankfurter = true;
            }
            RateLookup::Missing(need)
        }
    }
}

fn ecb_source_kind(a: FiatId, b: FiatId, ecb: &EcbTable) -> RateSource {
    if a == EUR_FIAT_ID || b == EUR_FIAT_ID {
        RateSource::EcbDirect(ecb.date)
    } else {
        RateSource::EcbViaEur(ecb.date)
    }
}

fn lookup_coin_to_target(
    coin: CoinId,
    target: CurrencyId,
    snap: &RatesSnapshot,
    now_s: i64,
) -> RateLookup {
    if target.is_coingecko_target() {
        return lookup_crypto_direct(coin, target, false, snap, now_s);
    }
    // Coin -> Coin reverse pair when target is a coin not in COINGECKO_TARGETS, if source coin is.
    if let CurrencyId::Coin(target_coin) = target
        && CurrencyId::Coin(coin).is_coingecko_target()
    {
        return lookup_crypto_direct(target_coin, CurrencyId::Coin(coin), true, snap, now_s);
    }
    RateLookup::Unsupported
}

fn lookup_fiat_to_coin(fiat: FiatId, coin: CoinId, snap: &RatesSnapshot, now_s: i64) -> RateLookup {
    let target = CurrencyId::Fiat(fiat);
    if !target.is_coingecko_target() {
        return RateLookup::Unsupported;
    }
    lookup_crypto_direct(coin, target, true, snap, now_s)
}

fn lookup_crypto_direct(
    coin: CoinId,
    target: CurrencyId,
    invert: bool,
    snap: &RatesSnapshot,
    now_s: i64,
) -> RateLookup {
    if let Some(quote) = snap.find_crypto(coin, target)
        && is_crypto_showable(quote.fetched_at, now_s)
    {
        let factor = if invert {
            1.0 / quote.price
        } else {
            quote.price
        };
        if !factor.is_finite() || factor <= 0.0 {
            return RateLookup::Unsupported;
        }
        let mut refresh = RatesNeed::default();
        if !is_crypto_fresh(quote.fetched_at, now_s) {
            refresh.crypto = Some((coin, target));
        }
        return RateLookup::Ready {
            factor,
            source: RateSource::CoinGecko(quote.last_updated_at),
            refresh,
        };
    }
    RateLookup::Missing(RatesNeed {
        crypto: Some((coin, target)),
        ..RatesNeed::default()
    })
}

/// Helper to check whether `table` is due at `now_s`.
#[must_use]
pub const fn is_frankfurter_due(table: &FrankfurterTable, now_s: i64) -> bool {
    now_s >= table.next_due
}

/// Returns `(title, opens_settings)` for a transient rates status row given `need` and `snap`.
#[must_use]
pub fn status_row_for_need(need: RatesNeed, snap: &RatesSnapshot) -> (&'static str, bool) {
    let failed_reason = if need.crypto.is_some() {
        match snap.coingecko_state {
            SourceState::Failed { reason, .. } => Some(reason),
            _ => None,
        }
    } else if need.frankfurter {
        match snap.frankfurter_state {
            SourceState::Failed { reason, .. } => Some(reason),
            _ => None,
        }
    } else if need.ecb {
        match (snap.ecb_state, snap.frankfurter_state) {
            (
                SourceState::Failed { reason, .. },
                SourceState::Failed { .. } | SourceState::Idle,
            ) => Some(reason),
            _ => None,
        }
    } else {
        None
    };

    match failed_reason {
        None => ("Getting rates\u{2026}", false),
        Some(super::store::RatesReason::Offline | super::store::RatesReason::Tls) => (
            "Rates unavailable. Flash can't reach the rate service.",
            false,
        ),
        Some(
            super::store::RatesReason::Proxy | super::store::RatesReason::ProxyAutoUnsupported,
        ) => (
            "Rates unavailable. The proxy refused the connection.",
            false,
        ),
        Some(super::store::RatesReason::Limited | super::store::RatesReason::Blocked)
            if !snap.coingecko_key_stored =>
        {
            (
                "CoinGecko is limiting this network. Add a free CoinGecko API key in Settings.",
                true,
            )
        }
        Some(super::store::RatesReason::Limited | super::store::RatesReason::Blocked) => (
            "CoinGecko is limiting requests. Try again in a minute.",
            false,
        ),
        Some(super::store::RatesReason::KeyRejected) => (
            "CoinGecko refused your API key. Check it in Settings.",
            true,
        ),
        Some(super::store::RatesReason::Server) => {
            ("The rate service had a problem. Try again later.", false)
        }
    }
}
