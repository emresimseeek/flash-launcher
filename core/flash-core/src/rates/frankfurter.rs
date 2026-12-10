//! Parsers for Frankfurter v2 (`/v2/rates?base=EUR`, primary) and v1 (`/v1/latest?base=EUR`,
//! documented fallback).
//!
//! Keeps only ISO 4217 fiat rows with `base == "EUR"`, dropping coins and metals so crypto keeps
//! one source (`CoinGecko`) and metals stay out of scope.

use serde_json::Value;

use super::currencies::lookup_fiat;
use super::ecb::RATES_REPLY_BODY_BYTES;
use super::fresh::{frankfurter_next_due, parse_iso_date};
use super::store::{FrankfurterEntry, FrankfurterTable, RatesReason};

/// Minimum kept ISO fiat rows required for a Frankfurter v2 table to be accepted.
pub const FRANKFURTER_MIN_RATES: usize = 100;
/// Minimum kept ISO fiat rows required for a Frankfurter v1 fallback table (ECB-sized).
pub const FRANKFURTER_V1_MIN_RATES: usize = 20;

/// Parses a Frankfurter v2 JSON array (`[{"date","base","quote","rate"}, ...]`).
pub fn parse_v2(
    bytes: &[u8],
    fetched_at: i64,
    checked_at: i64,
) -> Result<(FrankfurterTable, usize), RatesReason> {
    if bytes.len() > RATES_REPLY_BODY_BYTES {
        return Err(RatesReason::Server);
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|_| RatesReason::Server)?;
    let arr = root.as_array().ok_or(RatesReason::Server)?;
    let mut rates = Vec::with_capacity(arr.len());
    let mut dropped = 0_usize;

    for item in arr {
        let obj = item.as_object().ok_or(RatesReason::Server)?;
        let base = obj
            .get("base")
            .and_then(Value::as_str)
            .ok_or(RatesReason::Server)?;
        if base != "EUR" {
            dropped += 1;
            continue;
        }
        let quote = obj
            .get("quote")
            .and_then(Value::as_str)
            .ok_or(RatesReason::Server)?;
        let Some(fiat) = lookup_fiat(quote) else {
            dropped += 1;
            continue;
        };
        let date_str = obj
            .get("date")
            .and_then(Value::as_str)
            .ok_or(RatesReason::Server)?;
        let date = parse_iso_date(date_str).ok_or(RatesReason::Server)?;
        let rate = obj
            .get("rate")
            .and_then(Value::as_f64)
            .ok_or(RatesReason::Server)?;
        if !rate.is_finite() || rate <= 0.0 {
            return Err(RatesReason::Server);
        }
        rates.push(FrankfurterEntry { fiat, date, rate });
    }

    if rates.len() < FRANKFURTER_MIN_RATES {
        return Err(RatesReason::Server);
    }
    rates.sort_by_key(|e| e.fiat);
    for w in rates.windows(2) {
        if w[0].fiat == w[1].fiat {
            return Err(RatesReason::Server);
        }
    }

    Ok((
        FrankfurterTable {
            fetched_at,
            checked_at,
            next_due: frankfurter_next_due(fetched_at),
            rates,
        },
        dropped,
    ))
}

/// Parses a Frankfurter v1 JSON object (`{"base":"EUR","date":"YYYY-MM-DD","rates":{...}}`).
pub fn parse_v1(
    bytes: &[u8],
    fetched_at: i64,
    checked_at: i64,
) -> Result<(FrankfurterTable, usize), RatesReason> {
    if bytes.len() > RATES_REPLY_BODY_BYTES {
        return Err(RatesReason::Server);
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|_| RatesReason::Server)?;
    let obj = root.as_object().ok_or(RatesReason::Server)?;
    let base = obj
        .get("base")
        .and_then(Value::as_str)
        .ok_or(RatesReason::Server)?;
    if base != "EUR" {
        return Err(RatesReason::Server);
    }
    let date_str = obj
        .get("date")
        .and_then(Value::as_str)
        .ok_or(RatesReason::Server)?;
    let date = parse_iso_date(date_str).ok_or(RatesReason::Server)?;
    let map = obj
        .get("rates")
        .and_then(Value::as_object)
        .ok_or(RatesReason::Server)?;

    let mut rates = Vec::with_capacity(map.len());
    let mut dropped = 0_usize;
    for (quote, val) in map {
        let Some(fiat) = lookup_fiat(quote) else {
            dropped += 1;
            continue;
        };
        let rate = val.as_f64().ok_or(RatesReason::Server)?;
        if !rate.is_finite() || rate <= 0.0 {
            return Err(RatesReason::Server);
        }
        rates.push(FrankfurterEntry { fiat, date, rate });
    }

    if rates.len() < FRANKFURTER_V1_MIN_RATES {
        return Err(RatesReason::Server);
    }
    rates.sort_by_key(|e| e.fiat);
    for w in rates.windows(2) {
        if w[0].fiat == w[1].fiat {
            return Err(RatesReason::Server);
        }
    }

    Ok((
        FrankfurterTable {
            fetched_at,
            checked_at,
            next_due: frankfurter_next_due(fetched_at),
            rates,
        },
        dropped,
    ))
}
