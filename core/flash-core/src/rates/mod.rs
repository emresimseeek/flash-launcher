//! Online currency rates (ECB, Frankfurter, `CoinGecko`) and public IP (icanhazip, ipify).

pub mod cache_file;
pub mod client;
pub mod coingecko;
pub mod coins;
pub mod currencies;
pub mod ecb;
pub mod factor;
pub mod frankfurter;
pub mod fresh;
pub mod public_ip;
pub mod store;
pub mod worker;

#[cfg(test)]
mod tests;

pub use coins::{COINS, CoinDef, CoinId, lookup_coin};
pub use currencies::{
    COINGECKO_COIN_TARGETS, COINGECKO_FIAT_TARGETS, CURRENCY_WORDS, CurrencyId, EUR_FIAT_ID,
    FIAT_CURRENCIES, FiatDef, FiatId, lookup_currency, lookup_fiat,
};
pub use factor::{RateLookup, RateSource, RatesNeed, lookup_rate};
pub use store::{
    COINGECKO_KEY_MAX_BYTES, COINGECKO_KEYCHAIN_KEY, CRYPTO_QUOTE_SLOTS, CryptoQuote, EcbEntry,
    EcbTable, FrankfurterEntry, FrankfurterTable, PublicIpAnswer, RATES_FLAG_HOST_SERVICES,
    RATES_FLAG_KEY_REJECTED, RATES_FLAG_KEY_STORED, RATES_FLAG_KEYLESS_LIMITED, RATES_FLAG_ONLINE,
    RatesReason, RatesSecretKey, RatesSnapshot, RatesStatus, SourceState,
};
pub use worker::{
    FETCH_SETTLE_MS, RATES_WORKER_IDLE_MS, RatesKeyError, RatesService, RatesServiceConfig,
    RatesStats,
};
