//! Unit and worker tests for rates sources, tables, freshness, cache privacy, and worker lifecycle.

use std::collections::{BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_http::{ProxyChoice, ProxySetting};

use crate::clock::{CivilDate, CoreClock};
use crate::cloud::{HostServices, HostStatus, SecretReadResult};

use super::cache_file::{CacheData, CacheReadOutcome, load_cache, save_cache};
use super::client::{RatesHttpResponse, RatesTransport};
use super::coins::{COIN_TABLE_SIZE, COINS, lookup_coin};
use super::currencies::{
    COINGECKO_COIN_TARGETS, COINGECKO_FIAT_TARGETS, CURRENCY_WORDS, CurrencyId, FIAT_CURRENCIES,
    lookup_currency, lookup_fiat,
};
use super::ecb::{ECB_MIN_RATES, RATES_REPLY_BODY_BYTES, parse_raw};
use super::factor::{RateLookup, RateSource, RatesNeed, lookup_rate};
use super::frankfurter::{parse_v1, parse_v2};
use super::fresh::{
    CRYPTO_MAX_AGE_S, CRYPTO_SHOW_MAX_AGE_S, FRANKFURTER_MAX_AGE_S, PUBLIC_IP_MAX_AGE_S,
    RETRY_GAP_S, date_to_unix_s, ecb_next_due, format_rate_date, is_crypto_fresh,
    is_crypto_showable, is_public_ip_fresh, parse_iso_date, parse_retry_after, retry_deadline,
};
use super::public_ip::{parse_ipv4, parse_ipv6};
use super::store::{CryptoQuote, RatesReason, RatesSecretKey, RatesSnapshot};
use super::worker::{RatesService, RatesServiceConfig};

fn sample_ecb_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01" xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
  <Cube>
    <Cube time='2026-11-27'>
      <Cube currency='USD' rate='1.0957'/>
      <Cube currency='JPY' rate='174.81'/>
      <Cube currency='BGN' rate='1.9558'/>
      <Cube currency='CZK' rate='25.312'/>
      <Cube currency='DKK' rate='7.4581'/>
      <Cube currency='GBP' rate='0.8342'/>
      <Cube currency='HUF' rate='411.50'/>
      <Cube currency='PLN' rate='4.3012'/>
      <Cube currency='RON' rate='4.9765'/>
      <Cube currency='SEK' rate='11.5420'/>
      <Cube currency='CHF' rate='0.9315'/>
      <Cube currency='ISK' rate='145.9'/>
      <Cube currency='NOK' rate='11.685'/>
      <Cube currency='TRY' rate='55.6474'/>
      <Cube currency='AUD' rate='1.6210'/>
      <Cube currency='BRL' rate='6.3510'/>
      <Cube currency='CAD' rate='1.5190'/>
      <Cube currency='CNY' rate='7.9120'/>
      <Cube currency='HKD' rate='8.5180'/>
      <Cube currency='IDR' rate='17320.5'/>
      <Cube currency='ILS' rate='4.0510'/>
      <Cube currency='INR' rate='92.410'/>
      <Cube currency='KRW' rate='1521.4'/>
      <Cube currency='MXN' rate='22.140'/>
      <Cube currency='MYR' rate='4.8520'/>
      <Cube currency='NZD' rate='1.8420'/>
      <Cube currency='PHP' rate='64.310'/>
      <Cube currency='SGD' rate='1.4620'/>
      <Cube currency='THB' rate='37.540'/>
      <Cube currency='ZAR' rate='19.820'/>
    </Cube>
  </Cube>
</gesmes:Envelope>"#
}

fn sample_frankfurter_v2_json() -> String {
    let mut rows = Vec::new();
    // Add 105 ISO fiat currencies + a coin + a metal to verify filtering.
    for (i, def) in FIAT_CURRENCIES.iter().take(105).enumerate() {
        if def.code == "EUR" {
            continue;
        }
        let date = if def.code == "USD" {
            "2026-11-27"
        } else if def.code == "NGN" {
            "2026-11-29"
        } else {
            "2026-11-28"
        };
        let rate = if def.code == "USD" {
            1.0957
        } else if def.code == "NGN" {
            1601.2
        } else {
            1.5 + f64::from(u32::try_from(i).unwrap()) * 0.1
        };
        rows.push(format!(
            r#"{{"date":"{date}","base":"EUR","quote":"{}","rate":{rate}}}"#,
            def.code
        ));
    }
    rows.push(r#"{"date":"2026-11-29","base":"EUR","quote":"BTC","rate":0.000012}"#.to_owned());
    rows.push(r#"{"date":"2026-11-29","base":"EUR","quote":"XAU","rate":0.0004}"#.to_owned());
    format!("[{}]", rows.join(","))
}

#[test]
fn tables_are_sorted_unique_and_consistent() {
    for w in FIAT_CURRENCIES.windows(2) {
        assert!(
            w[0].code < w[1].code,
            "FIAT_CURRENCIES not strictly sorted: {} >= {}",
            w[0].code,
            w[1].code
        );
    }
    for def in FIAT_CURRENCIES {
        assert_eq!(def.code.len(), 3);
        assert!(def.minor_units <= 4);
        assert_eq!(
            lookup_fiat(def.code).map(super::currencies::FiatId::code),
            Some(def.code)
        );
    }
    assert_eq!(lookup_fiat("JPY").unwrap().minor_units(), 0);
    assert_eq!(lookup_fiat("KWD").unwrap().minor_units(), 3);
    assert_eq!(lookup_fiat("TRY").unwrap().minor_units(), 2);
    assert!(lookup_fiat("XAU").is_none());
    assert!(lookup_fiat("XDR").is_none());
    assert!(lookup_fiat("XXX").is_none());

    assert!(COINS.len() <= COIN_TABLE_SIZE);
    let mut ids = BTreeSet::new();
    for w in COINS.windows(2) {
        assert!(
            w[0].symbol < w[1].symbol,
            "COINS not strictly sorted: {} >= {}",
            w[0].symbol,
            w[1].symbol
        );
    }
    for coin in COINS {
        assert_ne!(coin.coingecko_id, "");
        assert!(coin.symbol.len() >= 2);
        assert!(
            ids.insert(coin.coingecko_id),
            "duplicate id: {}",
            coin.coingecko_id
        );
        assert!(
            lookup_fiat(coin.symbol).is_none(),
            "coin symbol collides with ISO fiat: {}",
            coin.symbol
        );
        assert_eq!(
            lookup_coin(coin.symbol).map(super::coins::CoinId::symbol),
            Some(coin.symbol)
        );
    }

    for w in CURRENCY_WORDS.windows(2) {
        assert!(w[0].0 < w[1].0, "CURRENCY_WORDS not sorted: {}", w[0].0);
    }
    for &(word, target) in CURRENCY_WORDS {
        assert_eq!(
            lookup_currency(word).map(CurrencyId::code),
            Some(target),
            "word alias mismatch: {word} -> {target}"
        );
    }

    for w in COINGECKO_FIAT_TARGETS.windows(2) {
        assert!(w[0] < w[1]);
    }
    for &code in COINGECKO_FIAT_TARGETS {
        assert!(
            lookup_fiat(code).is_some(),
            "COINGECKO_FIAT_TARGETS contains non-ISO code: {code}"
        );
    }
    for w in COINGECKO_COIN_TARGETS.windows(2) {
        assert!(w[0] < w[1]);
    }
    for &sym in COINGECKO_COIN_TARGETS {
        assert!(
            lookup_coin(sym).is_some(),
            "COINGECKO_COIN_TARGETS contains unknown coin: {sym}"
        );
    }
}

#[test]
fn no_unexpected_collisions_with_units_or_keywords() {
    let allowed_dual: BTreeSet<&str> = ["cup", "pound", "pounds"].into_iter().collect();
    let calc_keywords: &[&str] = &[
        "in",
        "to",
        "as",
        "of",
        "on",
        "off",
        "into",
        "bin",
        "binary",
        "oct",
        "octal",
        "dec",
        "decimal",
        "hex",
        "hexadecimal",
        "base",
        "now",
        "time",
        "days",
        "week",
        "unix",
        "next",
        "last",
        "this",
        "today",
        "tomorrow",
        "yesterday",
    ];
    for &kw in calc_keywords {
        assert!(
            lookup_currency(kw).is_none(),
            "currency collides with calculator keyword: {kw}"
        );
    }
    for def in FIAT_CURRENCIES {
        let lower = def.code.to_ascii_lowercase();
        if allowed_dual.contains(lower.as_str()) {
            continue;
        }
        assert!(
            !crate::plugins::calculator::is_unit_name(&lower),
            "fiat code collides with unit: {}",
            def.code
        );
    }
    for coin in COINS {
        let lower = coin.symbol.to_ascii_lowercase();
        assert!(
            !crate::plugins::calculator::is_unit_name(&lower),
            "coin symbol collides with unit: {}",
            coin.symbol
        );
    }
    for &(word, _) in CURRENCY_WORDS {
        if allowed_dual.contains(word) {
            continue;
        }
        assert!(
            !crate::plugins::calculator::is_unit_name(word),
            "currency word collides with unit: {word}"
        );
    }
}

#[test]
fn ecb_parser_handles_valid_and_invalid_inputs() {
    let parsed = parse_raw(sample_ecb_xml().as_bytes()).expect("valid ECB XML");
    assert_eq!(
        parsed.date,
        CivilDate {
            year: 2026,
            month: 11,
            day: 27
        }
    );
    assert_eq!(parsed.rates.len(), 30);
    assert_eq!(parsed.skipped, 0);
    let usd = lookup_fiat("USD").unwrap();
    let try_id = lookup_fiat("TRY").unwrap();
    let usd_rate = parsed.rates.iter().find(|e| e.fiat == usd).unwrap().rate;
    let try_rate = parsed.rates.iter().find(|e| e.fiat == try_id).unwrap().rate;
    assert!((usd_rate - 1.0957).abs() < 1e-12);
    assert!((try_rate - 55.6474).abs() < 1e-12);

    // Double quotes and reversed attribute order.
    let swapped = sample_ecb_xml().replace('\'', "\"").replace(
        "currency=\"USD\" rate=\"1.0957\"",
        "rate=\"1.0957\"   currency=\"USD\"",
    );
    assert!(parse_raw(swapped.as_bytes()).is_ok());

    // Unknown code skipped and counted.
    let with_unknown = sample_ecb_xml().replace(
        "<Cube currency='ZAR' rate='19.820'/>",
        "<Cube currency='ZAR' rate='19.820'/><Cube currency='FOO' rate='1.23'/>",
    );
    let p2 = parse_raw(with_unknown.as_bytes()).unwrap();
    assert_eq!(p2.skipped, 1);

    // Missing time refused.
    let no_time = sample_ecb_xml().replace("time='2026-11-27'", "");
    assert_eq!(parse_raw(no_time.as_bytes()), Err(RatesReason::Server));

    // Duplicate code refused.
    let dup = sample_ecb_xml().replace(
        "<Cube currency='ZAR' rate='19.820'/>",
        "<Cube currency='USD' rate='1.10'/>",
    );
    assert_eq!(parse_raw(dup.as_bytes()), Err(RatesReason::Server));

    // Zero / negative / NaN / inf / >24 byte rates refused.
    for bad in ["0", "-1.5", "NaN", "inf", "1.234567890123456789012345"] {
        let xml = sample_ecb_xml().replace("rate='1.0957'", &format!("rate='{bad}'"));
        assert_eq!(
            parse_raw(xml.as_bytes()),
            Err(RatesReason::Server),
            "bad={bad}"
        );
    }

    // Fewer than ECB_MIN_RATES refused.
    let mut small = String::from("<Cube time='2026-11-27'>");
    for def in FIAT_CURRENCIES.iter().take(ECB_MIN_RATES - 1) {
        let code = def.code;
        let _ = write!(small, "<Cube currency='{code}' rate='1.5'/>");
    }
    small.push_str("</Cube>");
    assert_eq!(parse_raw(small.as_bytes()), Err(RatesReason::Server));

    // Over body cap refused.
    let oversized = vec![b' '; RATES_REPLY_BODY_BYTES + 1];
    assert_eq!(parse_raw(&oversized), Err(RatesReason::Server));
}

#[test]
fn frankfurter_v2_and_v1_parsers() {
    let json = sample_frankfurter_v2_json();
    let (table, dropped) = parse_v2(json.as_bytes(), 1000, 1000).expect("valid v2");
    assert_eq!(table.rates.len(), 104);
    assert_eq!(dropped, 2);
    let ngn = lookup_fiat("NGN").unwrap();
    let (ngn_rate, ngn_day) = table.rate_for(ngn).unwrap();
    assert!((ngn_rate - 1601.2).abs() < 1e-9);
    assert_eq!(
        ngn_day,
        CivilDate {
            year: 2026,
            month: 11,
            day: 29
        }
    );

    // Non-array rejected.
    assert_eq!(parse_v2(b"{}", 1000, 1000), Err(RatesReason::Server));

    // v1 fallback shape.
    let mut pairs = Vec::new();
    for def in FIAT_CURRENCIES.iter().take(25) {
        if def.code == "EUR" {
            continue;
        }
        pairs.push(format!(r#""{}":1.25"#, def.code));
    }
    let v1 = format!(
        r#"{{"base":"EUR","date":"2026-11-27","rates":{{{}}}}}"#,
        pairs.join(",")
    );
    let (v1_table, _) = parse_v1(v1.as_bytes(), 1000, 1000).expect("valid v1");
    assert_eq!(v1_table.rates.len(), 25);
}

#[test]
fn coingecko_and_ip_parsers() {
    let body = br#"{"bitcoin":{"try":3063724,"last_updated_at":1795981886}}"#;
    let parsed = super::coingecko::parse(body, "bitcoin", "try", 100)
        .unwrap()
        .unwrap();
    assert!((parsed.price - 3_063_724.0).abs() < 1e-9);
    assert_eq!(parsed.last_updated_at, 1_795_981_886);

    // Missing target -> Ok(None).
    assert_eq!(
        super::coingecko::parse(br#"{"bitcoin":{}}"#, "bitcoin", "try", 100),
        Ok(None)
    );
    // Non-positive price -> Server error.
    assert_eq!(
        super::coingecko::parse(br#"{"bitcoin":{"try":0}}"#, "bitcoin", "try", 100),
        Err(RatesReason::Server)
    );

    assert_eq!(
        parse_ipv4(b"203.0.113.7\n"),
        Ok(Ipv4Addr::new(203, 0, 113, 7))
    );
    assert_eq!(
        parse_ipv6(b"2001:db8::7\n"),
        Ok("2001:db8::7".parse::<Ipv6Addr>().unwrap())
    );
    assert_eq!(parse_ipv4(b"2001:db8::7"), Err(RatesReason::Server));
    assert_eq!(parse_ipv4(b"012.004.002.000"), Err(RatesReason::Server));
    assert_eq!(parse_ipv4(&[b'1'; 65]), Err(RatesReason::Server));
    assert_eq!(parse_ipv4(b"<html>bad</html>"), Err(RatesReason::Server));
}

#[test]
fn freshness_and_backoff_edges() {
    // Friday 2026-11-27 -> next due Monday 2026-11-30 15:30 UTC.
    let fri = parse_iso_date("2026-11-27").unwrap();
    let mon_1530 = date_to_unix_s(parse_iso_date("2026-11-30").unwrap()) + 15 * 3600 + 30 * 60;
    assert_eq!(
        ecb_next_due(fri, date_to_unix_s(fri) + 16 * 3600, false),
        mon_1530
    );

    // Thursday 2026-11-26 checked unchanged on Friday 22:30 UTC -> moves past weekend to Monday 15:30 UTC.
    let thu = parse_iso_date("2026-11-26").unwrap();
    let fri_2230 = date_to_unix_s(fri) + 22 * 3600 + 30 * 60;
    assert_eq!(ecb_next_due(thu, fri_2230, true), mon_1530);

    // Frankfurter, crypto, and public IP edges.
    assert_eq!(
        super::fresh::frankfurter_next_due(1000),
        1000 + FRANKFURTER_MAX_AGE_S
    );
    assert!(is_crypto_fresh(1000, 1000 + CRYPTO_MAX_AGE_S - 1));
    assert!(!is_crypto_fresh(1000, 1000 + CRYPTO_MAX_AGE_S));
    assert!(is_crypto_showable(1000, 1000 + CRYPTO_SHOW_MAX_AGE_S - 1));
    assert!(!is_crypto_showable(1000, 1000 + CRYPTO_SHOW_MAX_AGE_S));
    assert!(is_public_ip_fresh(1000, 1000 + PUBLIC_IP_MAX_AGE_S - 1));
    assert!(!is_public_ip_fresh(1000, 1000 + PUBLIC_IP_MAX_AGE_S));

    // Backoff and Retry-After.
    assert_eq!(retry_deadline(1000, None), 1000 + RETRY_GAP_S);
    assert_eq!(retry_deadline(1000, Some("120")), 1120);
    assert_eq!(
        parse_retry_after(Some("Wed, 21 Oct 2026 07:28:00 GMT")),
        None
    );
    assert_eq!(
        retry_deadline(1000, Some("Wed, 21 Oct 2026 07:28:00 GMT")),
        1000 + RETRY_GAP_S
    );

    // Date label formatting (same year vs different year).
    let mut label = String::new();
    let now_2026 = date_to_unix_s(parse_iso_date("2026-11-29").unwrap());
    format_rate_date(fri, now_2026, &mut label);
    assert_eq!(label, "27 Nov");
    let old = parse_iso_date("2025-11-27").unwrap();
    format_rate_date(old, now_2026, &mut label);
    assert_eq!(label, "27 Nov 2025");
}

#[test]
fn cache_file_roundtrip_and_privacy_members() {
    let dir = flash_testkit::Scratch::new("flash-core", "rates-cache");
    let path = dir.path().join("rates").join("cache.json");
    let (ecb, _) = super::ecb::parse_table(sample_ecb_xml().as_bytes(), 1000, 1000, false).unwrap();
    let data = CacheData {
        ecb: Some(ecb),
        frankfurter: None,
        coingecko_key: true,
        coingecko_key_rejected: false,
    };
    save_cache(&path, &data).expect("save cache");

    // Inspect raw JSON keys: strictly v, ecb, frankfurter, coingecko_key, coingecko_key_rejected.
    let raw = std::fs::read_to_string(&path).unwrap();
    let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let keys: BTreeSet<&str> = val
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let expected: BTreeSet<&str> = [
        "v",
        "ecb",
        "frankfurter",
        "coingecko_key",
        "coingecko_key_rejected",
    ]
    .into_iter()
    .collect();
    assert_eq!(keys, expected);

    let CacheReadOutcome::Loaded(loaded) = load_cache(&path) else {
        panic!("expected Loaded");
    };
    assert!(loaded.ecb.is_some());
    assert!(loaded.coingecko_key);
    assert!(!loaded.coingecko_key_rejected);

    // Corrupt file is deleted.
    std::fs::write(&path, b"not json").unwrap();
    assert!(matches!(
        load_cache(&path),
        CacheReadOutcome::InvalidDeleted
    ));
    assert!(!path.exists());
}

#[test]
fn secret_key_debug_is_redacted() {
    let key = RatesSecretKey::parse("CG-demo-secret-canary-987654").unwrap();
    let dbg = format!("{key:?}");
    assert_eq!(dbg, "***");
    assert!(!dbg.contains("canary"));
    assert!(RatesSecretKey::parse("").is_err());
    assert!(RatesSecretKey::parse("bad space").is_err());
    assert!(RatesSecretKey::parse(&"a".repeat(129)).is_err());
}

#[test]
fn factor_lookup_rules_fiat_crypto_and_reverse() {
    let mut snap = RatesSnapshot {
        is_loaded: true,
        ..RatesSnapshot::default()
    };
    let now_s = date_to_unix_s(parse_iso_date("2026-11-28").unwrap());
    let (ecb, _) =
        super::ecb::parse_table(sample_ecb_xml().as_bytes(), now_s, now_s, false).unwrap();
    snap.ecb = Some(ecb);
    let btc = lookup_coin("BTC").unwrap();
    let usd = lookup_fiat("USD").unwrap();
    let try_id = lookup_fiat("TRY").unwrap();
    let egp = lookup_fiat("EGP").unwrap();
    snap.upsert_crypto(CryptoQuote {
        coin: btc,
        target: CurrencyId::Fiat(usd),
        price: 91_456.0,
        last_updated_at: now_s - 60,
        fetched_at: now_s - 60,
    });

    // Fiat cross rate via EUR.
    let RateLookup::Ready { factor, source, .. } = lookup_rate(
        CurrencyId::Fiat(usd),
        CurrencyId::Fiat(try_id),
        &snap,
        now_s,
    ) else {
        panic!("expected Ready");
    };
    assert!((factor - (55.6474 / 1.0957)).abs() < 1e-9);
    assert!(matches!(source, RateSource::EcbViaEur(_)));

    // Reverse quote: 100 USD -> BTC.
    let RateLookup::Ready {
        factor: inv,
        source: src,
        ..
    } = lookup_rate(CurrencyId::Fiat(usd), CurrencyId::Coin(btc), &snap, now_s)
    else {
        panic!("expected Ready inverse");
    };
    assert!((100.0 * inv - (100.0 / 91_456.0)).abs() < 1e-12);
    assert!(matches!(src, RateSource::CoinGecko(_)));

    // Unsupported CoinGecko target -> Unsupported.
    assert_eq!(
        lookup_rate(CurrencyId::Coin(btc), CurrencyId::Fiat(egp), &snap, now_s),
        RateLookup::Unsupported
    );
}

struct FakeHost {
    secrets: Mutex<std::collections::HashMap<String, Vec<u8>>>,
    proxy_reads: AtomicUsize,
}

impl FakeHost {
    fn new() -> Self {
        Self {
            secrets: Mutex::new(std::collections::HashMap::new()),
            proxy_reads: AtomicUsize::new(0),
        }
    }
}

impl HostServices for FakeHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        self.proxy_reads.fetch_add(1, Ordering::Relaxed);
        Ok(String::new())
    }
}

struct ScriptedTransport {
    replies: Mutex<VecDeque<Result<RatesHttpResponse, RatesReason>>>,
    log: Mutex<Vec<(String, String, bool)>>,
}

impl ScriptedTransport {
    fn new(replies: Vec<Result<RatesHttpResponse, RatesReason>>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            log: Mutex::new(Vec::new()),
        }
    }
}

impl RatesTransport for ScriptedTransport {
    fn get(
        &self,
        url: &str,
        accept: &str,
        api_key: Option<&str>,
        _proxy: &ProxyChoice,
        _max_body_bytes: usize,
    ) -> Result<RatesHttpResponse, RatesReason> {
        self.log
            .lock()
            .unwrap()
            .push((url.to_owned(), accept.to_owned(), api_key.is_some()));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(RatesReason::Offline))
    }
}

fn wait_until(cond: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for worker");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn worker_fetches_ecb_and_retries_coingecko_with_key() {
    let dir = flash_testkit::Scratch::new("flash-core", "rates-worker");
    let clock = Arc::new(CoreClock::fixed(
        date_to_unix_s(parse_iso_date("2026-11-28").unwrap()) * 1000,
    ));
    let host = Arc::new(FakeHost::new());
    let latest = Arc::new(AtomicU64::new(1));
    let stale_count = Arc::new(AtomicUsize::new(0));
    let stale_c = Arc::clone(&stale_count);

    let transport = Arc::new(ScriptedTransport::new(vec![
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: sample_ecb_xml().as_bytes().to_vec(),
        }),
        Ok(RatesHttpResponse {
            status: 429,
            retry_after: None,
            body: Vec::new(),
        }),
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: br#"{"bitcoin":{"usd":91456,"last_updated_at":1795981886}}"#.to_vec(),
        }),
    ]));

    let svc = RatesService::with_transport(
        RatesServiceConfig {
            data_dir: dir.path().to_path_buf(),
            clock,
            host: Some(host.clone()),
            latest_query: latest,
            on_stale: Arc::new(move || {
                stale_c.fetch_add(1, Ordering::Relaxed);
            }),
            user_agent: "Flash/0.0.0-test".to_owned(),
            online_rates: true,
            proxy_setting: ProxySetting::System,
        },
        transport.clone(),
        5,
        200,
    );

    // Store key first so CoinGecko 429 retries with it.
    svc.set_key(Some("CG-demo-test-key")).unwrap();
    assert_eq!(host.proxy_reads.load(Ordering::Relaxed), 0);

    let btc = lookup_coin("BTC").unwrap();
    let usd = lookup_fiat("USD").unwrap();
    svc.want(
        RatesNeed {
            ecb: true,
            crypto: Some((btc, CurrencyId::Fiat(usd))),
            ..RatesNeed::default()
        },
        1,
    );

    wait_until(|| {
        let s = svc.snapshot();
        s.ecb.is_some() && s.find_crypto(btc, CurrencyId::Fiat(usd)).is_some()
    });

    assert_eq!(host.proxy_reads.load(Ordering::Relaxed), 1);
    let log = transport.log.lock().unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0].1, "text/xml");
    assert!(!log[1].2); // keyless first
    assert!(log[2].2); // retried with key
    drop(log);
    svc.shutdown();
}

#[test]
fn worker_idle_costs_nothing_and_clears_ip() {
    let dir = flash_testkit::Scratch::new("flash-core", "rates-idle");
    let clock = Arc::new(CoreClock::fixed(
        date_to_unix_s(parse_iso_date("2026-11-28").unwrap()) * 1000,
    ));
    let host = Arc::new(FakeHost::new());
    let latest = Arc::new(AtomicU64::new(1));
    let transport = Arc::new(ScriptedTransport::new(vec![
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: b"203.0.113.7\n".to_vec(),
        }),
        Err(RatesReason::Offline),
        Err(RatesReason::Offline),
    ]));

    let svc = RatesService::with_transport(
        RatesServiceConfig {
            data_dir: dir.path().to_path_buf(),
            clock,
            host: Some(host.clone()),
            latest_query: latest,
            on_stale: Arc::new(|| {}),
            user_agent: "Flash/0.0.0-test".to_owned(),
            online_rates: true,
            proxy_setting: ProxySetting::System,
        },
        transport,
        5,
        50,
    );

    // Before any want: zero threads, zero cache reads, zero requests.
    assert_eq!(svc.stats().threads_started.load(Ordering::Relaxed), 0);
    assert_eq!(svc.stats().cache_reads.load(Ordering::Relaxed), 0);
    assert_eq!(svc.stats().requests_sent.load(Ordering::Relaxed), 0);

    svc.want(
        RatesNeed {
            public_ip: true,
            ..RatesNeed::default()
        },
        1,
    );
    wait_until(|| svc.snapshot().public_ip.is_some());
    assert_eq!(
        svc.snapshot().public_ip.unwrap().ipv4,
        Some(Ipv4Addr::new(203, 0, 113, 7))
    );
    assert_eq!(svc.snapshot().public_ip.unwrap().ipv6, None);

    // After idle timeout (50 ms), public IP is cleared from RAM.
    wait_until(|| svc.snapshot().public_ip.is_none());
    svc.shutdown();
}

#[test]
fn set_key_invalidates_live_worker_cache_and_backoff() {
    let dir = flash_testkit::Scratch::new("flash-core", "rates-key-gen");
    let clock = Arc::new(CoreClock::fixed(
        date_to_unix_s(parse_iso_date("2026-11-28").unwrap()) * 1000,
    ));
    let host = Arc::new(FakeHost::new());
    let latest = Arc::new(AtomicU64::new(1));

    // Request 1: keyless -> 429; Request 2: old key -> 401 (marks rejected + backoff);
    // After set_key(new): Request 3: keyless -> 429; Request 4: new key -> 200.
    let transport = Arc::new(ScriptedTransport::new(vec![
        Ok(RatesHttpResponse {
            status: 429,
            retry_after: None,
            body: Vec::new(),
        }),
        Ok(RatesHttpResponse {
            status: 401,
            retry_after: None,
            body: Vec::new(),
        }),
        Ok(RatesHttpResponse {
            status: 429,
            retry_after: None,
            body: Vec::new(),
        }),
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: br#"{"bitcoin":{"usd":92000,"last_updated_at":1795981886}}"#.to_vec(),
        }),
    ]));

    let svc = RatesService::with_transport(
        RatesServiceConfig {
            data_dir: dir.path().to_path_buf(),
            clock,
            host: Some(host.clone()),
            latest_query: Arc::clone(&latest),
            on_stale: Arc::new(|| {}),
            user_agent: "Flash/0.0.0-test".to_owned(),
            online_rates: true,
            proxy_setting: ProxySetting::System,
        },
        transport.clone(),
        5,
        2_000, // keep worker alive across set_key
    );

    svc.set_key(Some("CG-old-bad-key")).unwrap();
    let btc = lookup_coin("BTC").unwrap();
    let usd = lookup_fiat("USD").unwrap();
    svc.want(
        RatesNeed {
            crypto: Some((btc, CurrencyId::Fiat(usd))),
            ..RatesNeed::default()
        },
        1,
    );
    wait_until(|| {
        let snap = svc.snapshot();
        snap.coingecko_key_rejected
            && matches!(
                snap.coingecko_state,
                super::store::SourceState::Failed { .. }
            )
    });
    assert_eq!(svc.stats().threads_started.load(Ordering::Relaxed), 1);

    // Updating the key while the worker is still alive must clear backoff and re-read keychain.
    svc.set_key(Some("CG-new-good-key")).unwrap();
    assert!(!svc.snapshot().coingecko_key_rejected);
    assert!(matches!(
        svc.snapshot().coingecko_state,
        super::store::SourceState::Idle
    ));

    latest.store(2, Ordering::Release);
    svc.want(
        RatesNeed {
            crypto: Some((btc, CurrencyId::Fiat(usd))),
            ..RatesNeed::default()
        },
        2,
    );
    wait_until(|| {
        svc.snapshot()
            .find_crypto(btc, CurrencyId::Fiat(usd))
            .is_some()
    });
    assert_eq!(svc.stats().threads_started.load(Ordering::Relaxed), 1);
    assert_eq!(transport.log.lock().unwrap().len(), 4);
    svc.shutdown();
}

#[test]
fn failed_ecb_refresh_while_due_falls_back_to_frankfurter() {
    let dir = flash_testkit::Scratch::new("flash-core", "rates-ecb-fallback");
    // Seed on Friday 2026-11-27, then advance clock past Monday 2026-11-30 15:30 UTC so ECB is due.
    let fri_ms = (date_to_unix_s(parse_iso_date("2026-11-27").unwrap()) + 16 * 3600) * 1000;
    let tue_ms = (date_to_unix_s(parse_iso_date("2026-12-01").unwrap()) + 12 * 3600) * 1000;
    let clock = Arc::new(CoreClock::fixed(fri_ms));
    let latest = Arc::new(AtomicU64::new(1));

    let mut ff_entries = Vec::new();
    for def in FIAT_CURRENCIES.iter().take(105) {
        if def.code == "EUR" {
            continue;
        }
        ff_entries.push(format!(
            r#"{{"date":"2026-12-01","base":"EUR","quote":"{}","rate":1.2}}"#,
            def.code
        ));
    }
    let ff_body = format!("[{}]", ff_entries.join(","));

    let transport = Arc::new(ScriptedTransport::new(vec![
        Err(RatesReason::Offline),
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: ff_body.into_bytes(),
        }),
    ]));

    let svc = RatesService::with_transport(
        RatesServiceConfig {
            data_dir: dir.path().to_path_buf(),
            clock: Arc::clone(&clock),
            host: None,
            latest_query: latest,
            on_stale: Arc::new(|| {}),
            user_agent: "Flash/0.0.0-test".to_owned(),
            online_rates: true,
            proxy_setting: ProxySetting::System,
        },
        transport.clone(),
        5,
        200,
    );

    svc.seed_ecb(sample_ecb_xml().as_bytes()).unwrap();
    assert!(svc.snapshot().ecb.is_some());
    assert!(svc.snapshot().frankfurter.is_none());

    // Advance past ECB next_due; ECB fails -> worker must fall back to Frankfurter.
    clock.set_fake(tue_ms);
    svc.want(
        RatesNeed {
            ecb: true,
            ..RatesNeed::default()
        },
        1,
    );
    wait_until(|| svc.snapshot().frankfurter.is_some());
    assert_eq!(transport.log.lock().unwrap().len(), 2);
    svc.shutdown();
}

#[test]
fn idle_exit_clears_ip_before_releasing_worker_slot() {
    let dir = flash_testkit::Scratch::new("flash-core", "rates-idle-respawn");
    let clock = Arc::new(CoreClock::fixed(
        date_to_unix_s(parse_iso_date("2026-11-28").unwrap()) * 1000,
    ));
    let latest = Arc::new(AtomicU64::new(1));
    let transport = Arc::new(ScriptedTransport::new(vec![
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: b"203.0.113.1\n".to_vec(),
        }),
        Err(RatesReason::Offline),
        Err(RatesReason::Offline),
        Ok(RatesHttpResponse {
            status: 200,
            retry_after: None,
            body: b"203.0.113.2\n".to_vec(),
        }),
        Err(RatesReason::Offline),
        Err(RatesReason::Offline),
    ]));

    let svc = RatesService::with_transport(
        RatesServiceConfig {
            data_dir: dir.path().to_path_buf(),
            clock,
            host: None,
            latest_query: Arc::clone(&latest),
            on_stale: Arc::new(|| {}),
            user_agent: "Flash/0.0.0-test".to_owned(),
            online_rates: true,
            proxy_setting: ProxySetting::System,
        },
        transport,
        5,
        40,
    );

    svc.want(
        RatesNeed {
            public_ip: true,
            ..RatesNeed::default()
        },
        1,
    );
    wait_until(|| svc.snapshot().public_ip.is_some());
    wait_until(|| svc.snapshot().public_ip.is_none());

    // Spawning a second worker must populate the fresh IP without the prior worker wiping it.
    latest.store(2, Ordering::Release);
    svc.want(
        RatesNeed {
            public_ip: true,
            ..RatesNeed::default()
        },
        2,
    );
    wait_until(|| {
        svc.snapshot()
            .public_ip
            .is_some_and(|ip| ip.ipv4 == Some(Ipv4Addr::new(203, 0, 113, 2)))
    });
    assert_eq!(svc.stats().threads_started.load(Ordering::Relaxed), 2);
    svc.shutdown();
}
