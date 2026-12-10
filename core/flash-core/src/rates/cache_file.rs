//! Atomic JSON disk cache codec for `<data>/rates/cache.json`.
//!
//! Stores fiat tables (ECB and Frankfurter) and the boolean `CoinGecko` key flags only.
//! Never writes crypto prices, public IP addresses, API keys, expressions, or amounts.

use std::fs;
use std::io::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::currencies::lookup_fiat;
use super::ecb::ECB_MIN_RATES;
use super::frankfurter::FRANKFURTER_V1_MIN_RATES;
use super::fresh::{ecb_next_due, format_iso_date, frankfurter_next_due, parse_iso_date};
use super::store::{EcbEntry, EcbTable, FrankfurterEntry, FrankfurterTable};

/// Maximum accepted cache file size in bytes (128 KiB).
pub const RATES_CACHE_BYTES: usize = 128 * 1024;
const CACHE_VERSION: u32 = 1;

/// Decoded contents of `<data>/rates/cache.json`.
#[derive(Debug, Clone, Default)]
pub struct CacheData {
    /// Cached ECB table, if valid.
    pub ecb: Option<EcbTable>,
    /// Cached Frankfurter table, if valid.
    pub frankfurter: Option<FrankfurterTable>,
    /// Whether a `CoinGecko` Demo API key is stored in the OS keychain.
    pub coingecko_key: bool,
    /// Whether `CoinGecko` rejected the stored key (HTTP 401).
    pub coingecko_key_rejected: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiskCache {
    v: u32,
    ecb: Option<DiskEcb>,
    frankfurter: Option<DiskFrankfurter>,
    coingecko_key: bool,
    coingecko_key_rejected: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiskEcb {
    date: String,
    fetched_at: i64,
    checked_at: i64,
    unchanged: bool,
    rates: Vec<(String, f64)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiskFrankfurter {
    fetched_at: i64,
    checked_at: i64,
    rates: Vec<(String, String, f64)>,
}

/// Outcome of reading `<data>/rates/cache.json`.
#[derive(Debug)]
pub enum CacheReadOutcome {
    /// No cache file exists yet.
    Missing,
    /// Valid cache loaded.
    Loaded(CacheData),
    /// Corrupt, oversized, or unknown-version cache was deleted.
    InvalidDeleted,
}

/// Reads and validates `<data>/rates/cache.json`. Deletes invalid or oversized files.
pub fn load_cache(path: &Path) -> CacheReadOutcome {
    let Ok(meta) = fs::metadata(path) else {
        return CacheReadOutcome::Missing;
    };
    if meta.len() > RATES_CACHE_BYTES as u64 {
        let _ = fs::remove_file(path);
        return CacheReadOutcome::InvalidDeleted;
    }
    let Ok(bytes) = fs::read(path) else {
        return CacheReadOutcome::Missing;
    };
    if bytes.len() > RATES_CACHE_BYTES {
        let _ = fs::remove_file(path);
        return CacheReadOutcome::InvalidDeleted;
    }
    let Ok(disk) = serde_json::from_slice::<DiskCache>(&bytes) else {
        let _ = fs::remove_file(path);
        return CacheReadOutcome::InvalidDeleted;
    };
    if disk.v != CACHE_VERSION {
        let _ = fs::remove_file(path);
        return CacheReadOutcome::InvalidDeleted;
    }
    let ecb = disk.ecb.and_then(decode_ecb);
    let frankfurter = disk.frankfurter.and_then(decode_frankfurter);
    CacheReadOutcome::Loaded(CacheData {
        ecb,
        frankfurter,
        coingecko_key: disk.coingecko_key,
        coingecko_key_rejected: disk.coingecko_key_rejected,
    })
}

/// Atomically writes `data` to `<data>/rates/cache.json` via tmp file + rename.
pub fn save_cache(path: &Path, data: &CacheData) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let disk = DiskCache {
        v: CACHE_VERSION,
        ecb: data.ecb.as_ref().map(encode_ecb),
        frankfurter: data.frankfurter.as_ref().map(encode_frankfurter),
        coingecko_key: data.coingecko_key,
        coingecko_key_rejected: data.coingecko_key_rejected,
    };
    let bytes = serde_json::to_vec(&disk)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

fn encode_ecb(table: &EcbTable) -> DiskEcb {
    DiskEcb {
        date: format_iso_date(table.date),
        fetched_at: table.fetched_at,
        checked_at: table.checked_at,
        unchanged: table.unchanged,
        rates: table
            .rates
            .iter()
            .map(|e| (e.fiat.code().to_owned(), e.rate))
            .collect(),
    }
}

fn decode_ecb(disk: DiskEcb) -> Option<EcbTable> {
    let date = parse_iso_date(&disk.date)?;
    let mut rates = Vec::with_capacity(disk.rates.len());
    for (code, rate) in disk.rates {
        let fiat = lookup_fiat(&code)?;
        if !rate.is_finite() || rate <= 0.0 {
            return None;
        }
        rates.push(EcbEntry { fiat, rate });
    }
    if rates.len() < ECB_MIN_RATES {
        return None;
    }
    rates.sort_by_key(|e| e.fiat);
    for w in rates.windows(2) {
        if w[0].fiat == w[1].fiat {
            return None;
        }
    }
    let next_due = ecb_next_due(date, disk.checked_at, disk.unchanged);
    Some(EcbTable {
        date,
        fetched_at: disk.fetched_at,
        checked_at: disk.checked_at,
        unchanged: disk.unchanged,
        next_due,
        rates,
    })
}

fn encode_frankfurter(table: &FrankfurterTable) -> DiskFrankfurter {
    DiskFrankfurter {
        fetched_at: table.fetched_at,
        checked_at: table.checked_at,
        rates: table
            .rates
            .iter()
            .map(|e| (e.fiat.code().to_owned(), format_iso_date(e.date), e.rate))
            .collect(),
    }
}

fn decode_frankfurter(disk: DiskFrankfurter) -> Option<FrankfurterTable> {
    let mut rates = Vec::with_capacity(disk.rates.len());
    for (code, date_str, rate) in disk.rates {
        let fiat = lookup_fiat(&code)?;
        let date = parse_iso_date(&date_str)?;
        if !rate.is_finite() || rate <= 0.0 {
            return None;
        }
        rates.push(FrankfurterEntry { fiat, date, rate });
    }
    if rates.len() < FRANKFURTER_V1_MIN_RATES {
        return None;
    }
    rates.sort_by_key(|e| e.fiat);
    for w in rates.windows(2) {
        if w[0].fiat == w[1].fiat {
            return None;
        }
    }
    let next_due = frankfurter_next_due(disk.fetched_at);
    Some(FrankfurterTable {
        fetched_at: disk.fetched_at,
        checked_at: disk.checked_at,
        next_due,
        rates,
    })
}
