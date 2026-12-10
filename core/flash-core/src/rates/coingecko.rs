//! Parser for `CoinGecko` `/api/v3/simple/price` replies.

use serde_json::Value;

use super::ecb::RATES_REPLY_BODY_BYTES;
use super::store::RatesReason;

/// Parsed `CoinGecko` single-pair quote.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParsedCoinGecko {
    /// Positive finite price in the requested `vs_currency`.
    pub price: f64,
    /// `last_updated_at` Unix timestamp reported by `CoinGecko`, or `fallback_now_s` if absent.
    pub last_updated_at: i64,
}

/// Parses `{"<coin_id>":{"<vs_lower>":<price>,"last_updated_at":<ts>}}`.
///
/// Returns `Ok(None)` when the coin or target is absent from a valid JSON object (no quote).
/// Returns `Err(RatesReason::Server)` on malformed JSON, oversized body, or a non-positive price.
pub fn parse(
    bytes: &[u8],
    coin_id: &str,
    vs_lower: &str,
    fallback_now_s: i64,
) -> Result<Option<ParsedCoinGecko>, RatesReason> {
    if bytes.len() > RATES_REPLY_BODY_BYTES {
        return Err(RatesReason::Server);
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|_| RatesReason::Server)?;
    let obj = root.as_object().ok_or(RatesReason::Server)?;
    let Some(coin_val) = obj.get(coin_id) else {
        return Ok(None);
    };
    let coin_obj = coin_val.as_object().ok_or(RatesReason::Server)?;
    let Some(price_val) = coin_obj.get(vs_lower) else {
        return Ok(None);
    };
    let price = price_val.as_f64().ok_or(RatesReason::Server)?;
    if !price.is_finite() || price <= 0.0 {
        return Err(RatesReason::Server);
    }
    let last_updated_at = coin_obj
        .get("last_updated_at")
        .and_then(Value::as_i64)
        .filter(|&ts| ts > 0)
        .unwrap_or(fallback_now_s);
    Ok(Some(ParsedCoinGecko {
        price,
        last_updated_at,
    }))
}
