//! In-memory rates snapshot, source states, failure reasons, and redacted secret holder.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

use crate::clock::CivilDate;

use super::coins::CoinId;
use super::currencies::{CurrencyId, FiatId};

/// Maximum number of crypto quotes kept in RAM (oldest replaced first).
pub const CRYPTO_QUOTE_SLOTS: usize = 32;

/// Maximum byte length of a user-supplied `CoinGecko` Demo API key.
pub const COINGECKO_KEY_MAX_BYTES: usize = 128;

/// Keychain item key for the optional `CoinGecko` Demo API key.
pub const COINGECKO_KEYCHAIN_KEY: &str = "rates coingecko-demo-key";

/// Rates status flags (`FLASH_RATES_FLAG_*`).
pub const RATES_FLAG_ONLINE: u32 = 1;
/// App supplied host services (keychain + proxy).
pub const RATES_FLAG_HOST_SERVICES: u32 = 2;
/// A `CoinGecko` key is stored in the OS keychain.
pub const RATES_FLAG_KEY_STORED: u32 = 4;
/// `CoinGecko` rejected the stored key (HTTP 401).
pub const RATES_FLAG_KEY_REJECTED: u32 = 8;
/// The last keyless `CoinGecko` request was limited or blocked.
pub const RATES_FLAG_KEYLESS_LIMITED: u32 = 16;

/// Summary of the rates subsystem for `flash_rates_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RatesStatus {
    /// `RATES_FLAG_*` bitmask.
    pub flags: u32,
    /// Newest cached fiat table date as Unix seconds at 00:00 UTC, or `0` when none.
    pub fiat_date: i64,
}

/// Core-only classified failure reason for a rates or public-IP fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatesReason {
    /// Network unreachable, DNS failure, or timeout.
    Offline,
    /// TLS verification or handshake failure.
    Tls,
    /// Proxy refused `CONNECT`.
    Proxy,
    /// OS reports automatic proxy configuration only.
    ProxyAutoUnsupported,
    /// HTTP 429 rate limit.
    Limited,
    /// `CoinGecko` HTTP 403 / 1020 firewall block.
    Blocked,
    /// `CoinGecko` HTTP 401 with the stored key.
    KeyRejected,
    /// Unexpected HTTP status, redirect, oversized body, or parse error.
    Server,
}

/// Per-source fetch lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceState {
    /// Idle (not fetching, no active backoff).
    #[default]
    Idle,
    /// Fetch currently in flight or queued.
    Fetching,
    /// Last fetch failed; no retry before `retry_at` (Unix seconds).
    Failed {
        /// Classified reason.
        reason: RatesReason,
        /// Unix seconds before which no retry is attempted.
        retry_at: i64,
    },
}

/// One ECB EUR-base fiat rate entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EcbEntry {
    /// Target fiat currency index.
    pub fiat: FiatId,
    /// Units of `fiat` per 1 EUR (strictly positive, finite).
    pub rate: f64,
}

/// Parsed ECB daily reference rate table (EUR base).
#[derive(Debug, Clone, PartialEq)]
pub struct EcbTable {
    /// Publication date from `<Cube time='YYYY-MM-DD'>`.
    pub date: CivilDate,
    /// Unix seconds when this table was fetched.
    pub fetched_at: i64,
    /// Unix seconds when the ECB was last checked for updates.
    pub checked_at: i64,
    /// Whether the last check returned the same `date`.
    pub unchanged: bool,
    /// Unix seconds when the next refresh is due.
    pub next_due: i64,
    /// Sorted by `fiat` for O(log n) lookup.
    pub rates: Vec<EcbEntry>,
}

impl EcbTable {
    /// Looks up the EUR -> `fiat` rate (returns `1.0` for EUR).
    #[must_use]
    pub fn rate_for(&self, fiat: FiatId) -> Option<f64> {
        if fiat == super::currencies::EUR_FIAT_ID {
            return Some(1.0);
        }
        self.rates
            .binary_search_by_key(&fiat, |e| e.fiat)
            .ok()
            .map(|i| self.rates[i].rate)
    }
}

/// One Frankfurter EUR-base fiat rate entry with its own publication date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrankfurterEntry {
    /// Target fiat currency index.
    pub fiat: FiatId,
    /// Publication date of this row.
    pub date: CivilDate,
    /// Units of `fiat` per 1 EUR (strictly positive, finite).
    pub rate: f64,
}

/// Parsed Frankfurter fiat rate table (EUR base).
#[derive(Debug, Clone, PartialEq)]
pub struct FrankfurterTable {
    /// Unix seconds when this table was fetched.
    pub fetched_at: i64,
    /// Unix seconds when Frankfurter was last checked.
    pub checked_at: i64,
    /// Unix seconds when the next refresh is due.
    pub next_due: i64,
    /// Sorted by `fiat` for O(log n) lookup.
    pub rates: Vec<FrankfurterEntry>,
}

impl FrankfurterTable {
    /// Looks up `(rate, date)` for `fiat` (for EUR, uses the newest date in the table and `1.0`).
    #[must_use]
    pub fn rate_for(&self, fiat: FiatId) -> Option<(f64, CivilDate)> {
        if fiat == super::currencies::EUR_FIAT_ID {
            let newest = self.newest_date()?;
            return Some((1.0, newest));
        }
        self.rates
            .binary_search_by_key(&fiat, |e| e.fiat)
            .ok()
            .map(|i| (self.rates[i].rate, self.rates[i].date))
    }

    /// Returns the newest publication date among all rows in this table.
    #[must_use]
    pub fn newest_date(&self) -> Option<CivilDate> {
        self.rates
            .iter()
            .map(|e| e.date)
            .max_by_key(|&d| super::fresh::date_key(d))
    }
}

/// One `CoinGecko` crypto quote held in RAM only (never written to disk).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CryptoQuote {
    /// Coin being priced.
    pub coin: CoinId,
    /// Quote currency (fiat or supported coin).
    pub target: CurrencyId,
    /// Units of `target` per 1 `coin` (strictly positive, finite).
    pub price: f64,
    /// `CoinGecko` `last_updated_at` Unix seconds.
    pub last_updated_at: i64,
    /// Core clock Unix seconds when fetched.
    pub fetched_at: i64,
}

/// Last public IP lookup result held in RAM only (cleared on idle worker exit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicIpAnswer {
    /// Public IPv4 address if resolved.
    pub ipv4: Option<Ipv4Addr>,
    /// Public IPv6 address if resolved.
    pub ipv6: Option<Ipv6Addr>,
    /// Core clock Unix seconds when checked.
    pub checked_at: i64,
}

/// Immutable snapshot swapped atomically via `ArcSwap` for lock-free search reads.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent loaded and CoinGecko key/limit state flags"
)]
#[derive(Debug, Clone, Default)]
pub struct RatesSnapshot {
    /// Whether the disk cache has been read at least once in this core's lifetime.
    pub is_loaded: bool,
    /// Cached ECB table.
    pub ecb: Option<EcbTable>,
    /// Cached Frankfurter table.
    pub frankfurter: Option<FrankfurterTable>,
    /// Recent crypto quotes (RAM only, at most `CRYPTO_QUOTE_SLOTS`).
    pub crypto: Vec<CryptoQuote>,
    /// Last public IP lookup (RAM only).
    pub public_ip: Option<PublicIpAnswer>,
    /// ECB fetch state.
    pub ecb_state: SourceState,
    /// Frankfurter fetch state.
    pub frankfurter_state: SourceState,
    /// `CoinGecko` fetch state.
    pub coingecko_state: SourceState,
    /// Public IP fetch state.
    pub public_ip_state: SourceState,
    /// Whether a `CoinGecko` Demo API key is stored in the keychain.
    pub coingecko_key_stored: bool,
    /// Whether `CoinGecko` rejected the stored key (401).
    pub coingecko_key_rejected: bool,
    /// Whether the last keyless `CoinGecko` call was limited or blocked.
    pub keyless_limited: bool,
}

impl RatesSnapshot {
    /// Inserts or updates a crypto quote, evicting the oldest entry if over [`CRYPTO_QUOTE_SLOTS`].
    pub fn upsert_crypto(&mut self, quote: CryptoQuote) {
        if let Some(existing) = self
            .crypto
            .iter_mut()
            .find(|q| q.coin == quote.coin && q.target == quote.target)
        {
            *existing = quote;
            return;
        }
        if self.crypto.len() >= CRYPTO_QUOTE_SLOTS
            && let Some((oldest_idx, _)) = self
                .crypto
                .iter()
                .enumerate()
                .min_by_key(|(_, q)| q.fetched_at)
        {
            self.crypto.remove(oldest_idx);
        }
        self.crypto.push(quote);
    }

    /// Finds a cached crypto quote for `(coin, target)`.
    #[must_use]
    pub fn find_crypto(&self, coin: CoinId, target: CurrencyId) -> Option<CryptoQuote> {
        self.crypto
            .iter()
            .copied()
            .find(|q| q.coin == coin && q.target == target)
    }

    /// Returns the newest fiat publication date across ECB and Frankfurter as Unix seconds at 00:00 UTC.
    #[must_use]
    pub fn newest_fiat_date_unix_s(&self) -> i64 {
        let ecb_date = self.ecb.as_ref().map(|t| t.date);
        let ff_date = self
            .frankfurter
            .as_ref()
            .and_then(FrankfurterTable::newest_date);
        match (ecb_date, ff_date) {
            (Some(a), Some(b)) => super::fresh::date_to_unix_s(super::fresh::max_date(a, b)),
            (Some(d), None) | (None, Some(d)) => super::fresh::date_to_unix_s(d),
            (None, None) => 0,
        }
    }
}

/// Redacted holder for the user's optional `CoinGecko` Demo API key.
///
/// Backed by [`flash_plugin_host::SecretString`] so its heap bytes are volatile-zeroed on drop,
/// and hand-written `Debug` always prints `"***"` so no secret can ever reach logs.
#[derive(Clone, PartialEq, Eq)]
pub struct RatesSecretKey(flash_plugin_host::SecretString);

impl RatesSecretKey {
    /// Validates and constructs a key: 1..=`COINGECKO_KEY_MAX_BYTES` printable ASCII bytes without spaces.
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let b = raw.as_bytes();
        if b.is_empty() || b.len() > COINGECKO_KEY_MAX_BYTES {
            return Err("API key must be 1 to 128 printable ASCII characters without spaces");
        }
        if !b.iter().all(|&c| (0x21..=0x7E).contains(&c)) {
            return Err("API key must be 1 to 128 printable ASCII characters without spaces");
        }
        Ok(Self(flash_plugin_host::SecretString::from_text(raw)))
    }

    /// Returns the raw key string for placing in the `x-cg-demo-api-key` header.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Debug for RatesSecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}
