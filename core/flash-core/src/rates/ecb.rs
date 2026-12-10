//! Hand-written scanner for the ECB daily reference rates XML (`eurofxref-daily.xml`).
//!
//! Parses only the two `<Cube>` element shapes (`time` and `currency`+`rate`) without an XML
//! crate, bounding body size, rate text length, duplicate codes, and minimum row count.

use super::currencies::lookup_fiat;
use super::fresh::{ecb_next_due, parse_iso_date};
use super::store::{EcbEntry, EcbTable, RatesReason};
use crate::clock::CivilDate;

/// Maximum reply body size accepted from any rates endpoint (64 KiB).
pub const RATES_REPLY_BODY_BYTES: usize = 64 * 1024;
/// Minimum parsed ISO fiat rates required for an ECB file to be accepted.
pub const ECB_MIN_RATES: usize = 20;
/// Maximum byte length of one decimal rate string.
const MAX_RATE_TEXT_BYTES: usize = 24;

/// Parsed ECB payload plus count of unknown currency codes skipped.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedEcb {
    /// Parsed date from `<Cube time='...'>`.
    pub date: CivilDate,
    /// Sorted unique EUR-base rates.
    pub rates: Vec<EcbEntry>,
    /// Number of currency codes not in the ISO table that were skipped.
    pub skipped: usize,
}

/// Scans `bytes` as an ECB `eurofxref-daily.xml` document.
pub fn parse_raw(bytes: &[u8]) -> Result<ParsedEcb, RatesReason> {
    if bytes.len() > RATES_REPLY_BODY_BYTES {
        return Err(RatesReason::Server);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| RatesReason::Server)?;
    let mut date: Option<CivilDate> = None;
    let mut rates: Vec<EcbEntry> = Vec::with_capacity(32);
    let mut skipped = 0_usize;

    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[..gt];
        rest = &rest[gt + 1..];

        let trimmed = tag.trim();
        let Some(after_cube) = strip_cube_tag_name(trimmed) else {
            continue;
        };
        let attrs_text = after_cube.trim_end_matches('/').trim();
        if attrs_text.is_empty() {
            continue;
        }
        process_cube_attrs(attrs_text, &mut date, &mut rates, &mut skipped)?;
    }

    let date = date.ok_or(RatesReason::Server)?;
    if rates.len() < ECB_MIN_RATES {
        return Err(RatesReason::Server);
    }
    rates.sort_by_key(|e| e.fiat);
    for w in rates.windows(2) {
        if w[0].fiat == w[1].fiat {
            return Err(RatesReason::Server);
        }
    }
    Ok(ParsedEcb {
        date,
        rates,
        skipped,
    })
}

/// Parses `bytes` into an [`EcbTable`] stamped with `fetched_at`, `checked_at`, and `unchanged`.
pub fn parse_table(
    bytes: &[u8],
    fetched_at: i64,
    checked_at: i64,
    unchanged: bool,
) -> Result<(EcbTable, usize), RatesReason> {
    let parsed = parse_raw(bytes)?;
    let next_due = ecb_next_due(parsed.date, checked_at, unchanged);
    Ok((
        EcbTable {
            date: parsed.date,
            fetched_at,
            checked_at,
            unchanged,
            next_due,
            rates: parsed.rates,
        },
        parsed.skipped,
    ))
}

fn strip_cube_tag_name(tag: &str) -> Option<&str> {
    let rest = tag.strip_prefix("Cube")?;
    match rest.as_bytes().first() {
        Some(b' ' | b'\t' | b'\r' | b'\n' | b'/') | None => Some(rest),
        _ => None,
    }
}

fn process_cube_attrs(
    mut attrs: &str,
    date: &mut Option<CivilDate>,
    rates: &mut Vec<EcbEntry>,
    skipped: &mut usize,
) -> Result<(), RatesReason> {
    let mut time_val: Option<&str> = None;
    let mut currency_val: Option<&str> = None;
    let mut rate_val: Option<&str> = None;

    while !attrs.is_empty() {
        attrs = attrs.trim_start();
        if attrs.is_empty() {
            break;
        }
        let eq = attrs.find('=').ok_or(RatesReason::Server)?;
        let name = attrs[..eq].trim();
        let after_eq = attrs[eq + 1..].trim_start();
        let quote = after_eq
            .as_bytes()
            .first()
            .copied()
            .ok_or(RatesReason::Server)?;
        if !matches!(quote, b'\'' | b'"') {
            return Err(RatesReason::Server);
        }
        let val_start = &after_eq[1..];
        let end_q = val_start
            .find(char::from(quote))
            .ok_or(RatesReason::Server)?;
        let val = &val_start[..end_q];
        attrs = &val_start[end_q + 1..];

        match name {
            "time" => time_val = Some(val),
            "currency" => currency_val = Some(val),
            "rate" => rate_val = Some(val),
            _ => {}
        }
    }

    if let Some(t) = time_val {
        let parsed = parse_iso_date(t).ok_or(RatesReason::Server)?;
        *date = Some(parsed);
    }
    if let (Some(ccy), Some(rate_str)) = (currency_val, rate_val) {
        let rate = parse_positive_rate(rate_str)?;
        if let Some(fiat) = lookup_fiat(ccy) {
            if rates.iter().any(|e| e.fiat == fiat) {
                return Err(RatesReason::Server);
            }
            rates.push(EcbEntry { fiat, rate });
        } else {
            *skipped += 1;
        }
    }
    Ok(())
}

/// Parses a strictly positive, finite decimal rate string (at most 24 bytes).
pub(super) fn parse_positive_rate(text: &str) -> Result<f64, RatesReason> {
    if text.is_empty() || text.len() > MAX_RATE_TEXT_BYTES {
        return Err(RatesReason::Server);
    }
    let val: f64 = text.parse().map_err(|_| RatesReason::Server)?;
    if !val.is_finite() || val <= 0.0 {
        return Err(RatesReason::Server);
    }
    Ok(val)
}
