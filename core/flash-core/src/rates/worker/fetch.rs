//! Rates background worker loop and HTTP source fetchers (ECB, Frankfurter, `CoinGecko`, IP).

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flash_http::ProxyChoice;
use tracing::{debug, warn};

use crate::cloud::SecretReadResult;
use crate::sync::lock;

use super::super::client::{
    ECB_URL, FRANKFURTER_V2_URL, ICANHAZIP_V4_URL, ICANHAZIP_V6_URL, IPIFY_V4_URL, IPIFY_V6_URL,
    RatesHttpResponse, coingecko_url, ip_body_cap, rates_body_cap,
};
use super::super::coins::CoinId;
use super::super::currencies::CurrencyId;
use super::super::ecb;
use super::super::factor::RatesNeed;
use super::super::frankfurter;
use super::super::fresh::{ecb_next_due, is_crypto_fresh, is_public_ip_fresh, retry_deadline};
use super::super::public_ip;
use super::super::store::{
    COINGECKO_KEYCHAIN_KEY, CryptoQuote, PublicIpAnswer, RatesReason, RatesSecretKey,
    RatesSnapshot, SourceState,
};

use super::Inner;

pub(super) fn run_worker(inner: &Inner) {
    // Load disk cache first; a fresh cache satisfies the want with zero settle and zero proxy read.
    inner.ensure_cache_loaded(true);
    let mut cached_key: Option<RatesSecretKey> = None;
    let mut key_read_failed = false;
    let mut seen_key_gen = inner.key_generation.load(Ordering::Acquire);

    while let Some((need, query_no)) = wait_for_settled_want(inner) {
        let cur_key_gen = inner.key_generation.load(Ordering::Acquire);
        if cur_key_gen != seen_key_gen {
            seen_key_gen = cur_key_gen;
            cached_key = None;
            key_read_failed = false;
        }
        let now_s = inner.now_s();
        let need = prune_satisfied_need(need, &inner.snapshot.load(), now_s);
        if need.is_empty() {
            continue;
        }
        // Drop wants superseded by a newer query during the settle window.
        let latest = inner.latest_query.load(Ordering::Acquire);
        if query_no < latest {
            continue;
        }
        if !inner.online_rates.load(Ordering::Acquire) || inner.gate.is_closing() {
            continue;
        }
        run_operation(inner, need, &mut cached_key, &mut key_read_failed);
    }

    // Idle exit: drop any loaded CoinGecko key (public IP was cleared under the worker slot lock).
    drop(cached_key);
}

fn wait_for_settled_want(inner: &Inner) -> Option<(RatesNeed, u64)> {
    let mut slot = lock(&inner.slot);
    let idle_dur = Duration::from_millis(inner.idle_ms);
    let settle_dur = Duration::from_millis(inner.settle_ms);
    let idle_deadline = Instant::now() + idle_dur;

    loop {
        if slot.closing {
            slot.is_worker_running = false;
            return None;
        }
        if !slot.need.is_empty() {
            let now_s = inner.now_s();
            let pruned = prune_satisfied_need(slot.need, &inner.snapshot.load(), now_s);
            if pruned.is_empty() {
                slot.need = RatesNeed::default();
                continue;
            }
            if inner.settle_ms > 0 {
                let settle_end = Instant::now() + settle_dur;
                loop {
                    if slot.closing {
                        slot.is_worker_running = false;
                        return None;
                    }
                    let rem = settle_end.saturating_duration_since(Instant::now());
                    if rem.is_zero() {
                        break;
                    }
                    let (g, _) = inner
                        .wake
                        .wait_timeout(slot, rem)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    slot = g;
                }
            }
            if slot.closing {
                slot.is_worker_running = false;
                return None;
            }
            let need = std::mem::take(&mut slot.need);
            let q = slot.query_no;
            return Some((need, q));
        }

        let rem = idle_deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            // Clear RAM-only public IP while still owning the single-worker slot so a newly
            // spawned worker cannot have its fresher public IP wiped by this exiting thread.
            if !inner.gate.is_closing() {
                inner.update_snapshot(|s| {
                    s.public_ip = None;
                    s.public_ip_state = SourceState::Idle;
                });
            }
            slot.is_worker_running = false;
            return None;
        }
        let (g, _) = inner
            .wake
            .wait_timeout(slot, rem)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot = g;
    }
}

fn prune_satisfied_need(need: RatesNeed, snap: &RatesSnapshot, now_s: i64) -> RatesNeed {
    let mut out = RatesNeed::default();
    if need.ecb && snap.ecb.as_ref().is_none_or(|t| now_s >= t.next_due) {
        out.ecb = true;
    }
    if need.frankfurter
        && snap
            .frankfurter
            .as_ref()
            .is_none_or(|t| now_s >= t.next_due)
    {
        out.frankfurter = true;
    }
    if let Some((coin, target)) = need.crypto {
        let fresh = snap
            .find_crypto(coin, target)
            .is_some_and(|q| is_crypto_fresh(q.fetched_at, now_s));
        if !fresh {
            out.crypto = Some((coin, target));
        }
    }
    if need.public_ip
        && snap
            .public_ip
            .is_none_or(|ip| !is_public_ip_fresh(ip.checked_at, now_s))
    {
        out.public_ip = true;
    }
    out
}

fn run_operation(
    inner: &Inner,
    need: RatesNeed,
    cached_key: &mut Option<RatesSecretKey>,
    key_read_failed: &mut bool,
) {
    let proxy_setting = lock(&inner.proxy_setting).clone();
    inner.stats.proxy_reads.fetch_add(1, Ordering::Relaxed);
    let Some(proxy) = inner.gate.read_proxy(&proxy_setting, "www.ecb.europa.eu") else {
        return;
    };
    let proxy_label = match &proxy {
        ProxyChoice::Direct { .. } => "direct",
        ProxyChoice::Proxy(_) => "proxy",
    };
    debug!(target: "flash::rates", proxy_choice = proxy_label, "starting rates operation");

    let mut need_frankfurter = need.frankfurter;
    if need.ecb && !inner.gate.is_closing() {
        let ecb_ok = fetch_ecb(inner, &proxy);
        if !ecb_ok {
            let snap = inner.snapshot.load();
            let now_s = inner.now_s();
            let ff_due = snap
                .frankfurter
                .as_ref()
                .is_none_or(|t| now_s >= t.next_due);
            let ff_backing_off = matches!(
                snap.frankfurter_state,
                SourceState::Failed { retry_at, .. } if now_s < retry_at
            );
            if ff_due && !ff_backing_off {
                need_frankfurter = true;
            }
        }
    }
    if need_frankfurter && !inner.gate.is_closing() {
        fetch_frankfurter(inner, &proxy);
    }
    if let Some((coin, target)) = need.crypto
        && !inner.gate.is_closing()
    {
        fetch_coingecko(inner, &proxy, coin, target, cached_key, key_read_failed);
    }
    if need.public_ip && !inner.gate.is_closing() {
        fetch_public_ip(inner, &proxy);
    }
}

fn fetch_ecb(inner: &Inner, proxy: &ProxyChoice) -> bool {
    inner.update_snapshot(|s| s.ecb_state = SourceState::Fetching);
    inner.notify_stale();
    let started = Instant::now();
    inner.stats.requests_sent.fetch_add(1, Ordering::Relaxed);
    let resp = inner
        .transport
        .get(ECB_URL, "text/xml", None, proxy, rates_body_cap());
    let elapsed_ms = started.elapsed().as_millis();
    if inner.gate.is_closing() {
        return false;
    }
    let now_s = inner.now_s();
    match resp {
        Ok(r) if r.status == 200 => {
            let prev_date = inner.snapshot.load().ecb.as_ref().map(|t| t.date);
            match ecb::parse_raw(&r.body) {
                Ok(parsed) => {
                    let unchanged = prev_date == Some(parsed.date);
                    let fetched_at = if unchanged {
                        inner
                            .snapshot
                            .load()
                            .ecb
                            .as_ref()
                            .map_or(now_s, |t| t.fetched_at)
                    } else {
                        now_s
                    };
                    let next_due = ecb_next_due(parsed.date, now_s, unchanged);
                    let kept = parsed.rates.len();
                    let table = super::super::store::EcbTable {
                        date: parsed.date,
                        fetched_at,
                        checked_at: now_s,
                        unchanged,
                        next_due,
                        rates: parsed.rates,
                    };
                    debug!(
                        target: "flash::rates",
                        source = "ecb",
                        status = 200_u16,
                        duration_ms = elapsed_ms,
                        kept,
                        skipped = parsed.skipped,
                        "rates fetch ok"
                    );
                    inner.update_snapshot(|s| {
                        s.ecb = Some(table);
                        s.ecb_state = SourceState::Idle;
                    });
                    inner.save_current_cache();
                    inner.notify_stale();
                    true
                }
                Err(reason) => {
                    record_ecb_failure(inner, reason, None, now_s, 200, elapsed_ms);
                    false
                }
            }
        }
        Ok(r) => {
            let reason = classify_http_status(r.status, false);
            record_ecb_failure(
                inner,
                reason,
                r.retry_after.as_deref(),
                now_s,
                r.status,
                elapsed_ms,
            );
            false
        }
        Err(reason) => {
            record_ecb_failure(inner, reason, None, now_s, 0, elapsed_ms);
            false
        }
    }
}

fn record_ecb_failure(
    inner: &Inner,
    reason: RatesReason,
    retry_after: Option<&str>,
    now_s: i64,
    status: u16,
    elapsed_ms: u128,
) {
    debug!(
        target: "flash::rates",
        source = "ecb",
        status,
        duration_ms = elapsed_ms,
        reason = ?reason,
        "rates fetch failed"
    );
    let retry_at = retry_deadline(now_s, retry_after);
    inner.update_snapshot(|s| s.ecb_state = SourceState::Failed { reason, retry_at });
    inner.notify_stale();
}

fn fetch_frankfurter(inner: &Inner, proxy: &ProxyChoice) {
    inner.update_snapshot(|s| s.frankfurter_state = SourceState::Fetching);
    inner.notify_stale();
    let started = Instant::now();
    inner.stats.requests_sent.fetch_add(1, Ordering::Relaxed);
    let resp = inner.transport.get(
        FRANKFURTER_V2_URL,
        "application/json",
        None,
        proxy,
        rates_body_cap(),
    );
    let elapsed_ms = started.elapsed().as_millis();
    if inner.gate.is_closing() {
        return;
    }
    let now_s = inner.now_s();
    match resp {
        Ok(r) if r.status == 200 => match frankfurter::parse_v2(&r.body, now_s, now_s) {
            Ok((table, dropped)) => {
                debug!(
                    target: "flash::rates",
                    source = "frankfurter",
                    status = 200_u16,
                    duration_ms = elapsed_ms,
                    kept = table.rates.len(),
                    dropped,
                    "rates fetch ok"
                );
                inner.update_snapshot(|s| {
                    s.frankfurter = Some(table);
                    s.frankfurter_state = SourceState::Idle;
                });
                inner.save_current_cache();
                inner.notify_stale();
            }
            Err(reason) => {
                let retry_at = retry_deadline(now_s, None);
                inner.update_snapshot(|s| {
                    s.frankfurter_state = SourceState::Failed { reason, retry_at };
                });
                inner.notify_stale();
            }
        },
        Ok(r) => {
            let reason = classify_http_status(r.status, false);
            let retry_at = retry_deadline(now_s, r.retry_after.as_deref());
            debug!(
                target: "flash::rates",
                source = "frankfurter",
                status = r.status,
                duration_ms = elapsed_ms,
                reason = ?reason,
                "rates fetch failed"
            );
            inner.update_snapshot(|s| {
                s.frankfurter_state = SourceState::Failed { reason, retry_at };
            });
            inner.notify_stale();
        }
        Err(reason) => {
            let retry_at = retry_deadline(now_s, None);
            inner.update_snapshot(|s| {
                s.frankfurter_state = SourceState::Failed { reason, retry_at };
            });
            inner.notify_stale();
        }
    }
}

fn fetch_coingecko(
    inner: &Inner,
    proxy: &ProxyChoice,
    coin: CoinId,
    target: CurrencyId,
    cached_key: &mut Option<RatesSecretKey>,
    key_read_failed: &mut bool,
) {
    let start_gen = inner.key_generation.load(Ordering::Acquire);
    inner.update_snapshot(|s| s.coingecko_state = SourceState::Fetching);
    inner.notify_stale();
    let coin_id = coin.coingecko_id();
    let vs_lower = target.code().to_ascii_lowercase();
    let url = coingecko_url(coin_id, &vs_lower);

    let active_key = cached_key.as_ref().map(RatesSecretKey::as_str);
    let resp = send_coingecko(inner, &url, active_key, proxy);
    if inner.gate.is_closing() {
        return;
    }

    // Handle 401 with key -> mark rejected, drop key, retry once keyless.
    if active_key.is_some()
        && let Ok(r) = &resp
        && r.status == 401
    {
        *cached_key = None;
        if inner.key_generation.load(Ordering::Acquire) != start_gen {
            return;
        }
        inner.update_snapshot(|s| s.coingecko_key_rejected = true);
        inner.save_current_cache();
        let retry = send_coingecko(inner, &url, None, proxy);
        if inner.gate.is_closing() || inner.key_generation.load(Ordering::Acquire) != start_gen {
            return;
        }
        finish_coingecko(inner, coin, target, &vs_lower, retry, false, true);
        return;
    }

    // Handle 429/403 keyless when a key is stored -> read key once and retry once.
    if active_key.is_none()
        && let Ok(r) = &resp
        && matches!(r.status, 403 | 429)
    {
        inner.update_snapshot(|s| s.keyless_limited = true);
        let key_stored = inner.snapshot.load().coingecko_key_stored;
        if key_stored
            && !*key_read_failed
            && let Some(loaded) = load_coingecko_key(inner, key_read_failed)
        {
            let retry = send_coingecko(inner, &url, Some(loaded.as_str()), proxy);
            if inner.gate.is_closing() || inner.key_generation.load(Ordering::Acquire) != start_gen
            {
                return;
            }
            if let Ok(rr) = &retry
                && rr.status == 401
            {
                let now_s = inner.now_s();
                let retry_at = retry_deadline(now_s, rr.retry_after.as_deref());
                // Publish both fields in one snapshot so a concurrent set_key cannot observe a
                // half-written rejection or have its Idle state overwritten after cache I/O.
                inner.update_snapshot(|s| {
                    if inner.key_generation.load(Ordering::Acquire) == start_gen {
                        s.coingecko_key_rejected = true;
                        s.coingecko_state = SourceState::Failed {
                            reason: RatesReason::KeyRejected,
                            retry_at,
                        };
                    }
                });
                inner.save_current_cache();
                inner.notify_stale();
                return;
            }
            *cached_key = Some(loaded);
            finish_coingecko(inner, coin, target, &vs_lower, retry, true, false);
            return;
        }
    }

    finish_coingecko(
        inner,
        coin,
        target,
        &vs_lower,
        resp,
        active_key.is_some(),
        false,
    );
}

fn send_coingecko(
    inner: &Inner,
    url: &str,
    api_key: Option<&str>,
    proxy: &ProxyChoice,
) -> Result<RatesHttpResponse, RatesReason> {
    inner.stats.requests_sent.fetch_add(1, Ordering::Relaxed);
    let started = Instant::now();
    let res = inner
        .transport
        .get(url, "application/json", api_key, proxy, rates_body_cap());
    let elapsed_ms = started.elapsed().as_millis();
    let key_label = if api_key.is_some() { "stored" } else { "none" };
    match &res {
        Ok(r) => debug!(
            target: "flash::rates",
            source = "coingecko",
            status = r.status,
            duration_ms = elapsed_ms,
            key = key_label,
            "coingecko request done"
        ),
        Err(reason) => debug!(
            target: "flash::rates",
            source = "coingecko",
            duration_ms = elapsed_ms,
            key = key_label,
            reason = ?reason,
            "coingecko request error"
        ),
    }
    res
}

fn load_coingecko_key(inner: &Inner, key_read_failed: &mut bool) -> Option<RatesSecretKey> {
    match inner.gate.secret_read(COINGECKO_KEYCHAIN_KEY)? {
        SecretReadResult::Found(raw_bytes) => {
            let bytes = flash_plugin_host::SecretBytes::from_vec(raw_bytes);
            if let Some(k) = std::str::from_utf8(bytes.as_bytes())
                .ok()
                .and_then(|s| RatesSecretKey::parse(s).ok())
            {
                Some(k)
            } else {
                *key_read_failed = true;
                None
            }
        }
        SecretReadResult::NotFound => {
            inner.update_snapshot(|s| s.coingecko_key_stored = false);
            inner.save_current_cache();
            None
        }
        SecretReadResult::Denied(os)
        | SecretReadResult::TooLarge(os)
        | SecretReadResult::Failed(os) => {
            warn!(target: "flash::rates", host_status = os, "coingecko key read failed");
            *key_read_failed = true;
            None
        }
    }
}

fn finish_coingecko(
    inner: &Inner,
    coin: CoinId,
    target: CurrencyId,
    vs_lower: &str,
    resp: Result<RatesHttpResponse, RatesReason>,
    used_key: bool,
    was_rejected: bool,
) {
    let now_s = inner.now_s();
    match resp {
        Ok(r) if r.status == 200 => {
            match super::super::coingecko::parse(&r.body, coin.coingecko_id(), vs_lower, now_s) {
                Ok(Some(parsed)) => {
                    inner.update_snapshot(|s| {
                        s.upsert_crypto(CryptoQuote {
                            coin,
                            target,
                            price: parsed.price,
                            last_updated_at: parsed.last_updated_at,
                            fetched_at: now_s,
                        });
                        s.coingecko_state = SourceState::Idle;
                        if !used_key {
                            s.keyless_limited = false;
                        }
                    });
                    inner.notify_stale();
                }
                Ok(None) => {
                    let retry_at = retry_deadline(now_s, None);
                    inner.update_snapshot(|s| {
                        s.coingecko_state = SourceState::Failed {
                            reason: RatesReason::Server,
                            retry_at,
                        };
                    });
                    inner.notify_stale();
                }
                Err(reason) => {
                    let retry_at = retry_deadline(now_s, None);
                    inner.update_snapshot(|s| {
                        s.coingecko_state = SourceState::Failed { reason, retry_at };
                    });
                    inner.notify_stale();
                }
            }
        }
        Ok(r) => {
            let reason = if was_rejected && matches!(r.status, 403 | 429) {
                RatesReason::KeyRejected
            } else {
                classify_http_status(r.status, used_key)
            };
            let retry_at = retry_deadline(now_s, r.retry_after.as_deref());
            inner.update_snapshot(|s| {
                if !used_key && matches!(reason, RatesReason::Limited | RatesReason::Blocked) {
                    s.keyless_limited = true;
                }
                s.coingecko_state = SourceState::Failed { reason, retry_at };
            });
            inner.notify_stale();
        }
        Err(reason) => {
            let retry_at = retry_deadline(now_s, None);
            inner.update_snapshot(|s| {
                s.coingecko_state = SourceState::Failed { reason, retry_at };
            });
            inner.notify_stale();
        }
    }
}

fn fetch_public_ip(inner: &Inner, proxy: &ProxyChoice) {
    inner.update_snapshot(|s| s.public_ip_state = SourceState::Fetching);
    inner.notify_stale();

    let v4 = fetch_ip_family(
        inner,
        proxy,
        ICANHAZIP_V4_URL,
        IPIFY_V4_URL,
        public_ip::parse_ipv4,
    );
    if inner.gate.is_closing() {
        return;
    }
    let v6 = fetch_ip_family(
        inner,
        proxy,
        ICANHAZIP_V6_URL,
        IPIFY_V6_URL,
        public_ip::parse_ipv6,
    );
    if inner.gate.is_closing() {
        return;
    }

    let now_s = inner.now_s();
    match (v4, v6) {
        (Ok(ip4), Ok(ip6)) => publish_ip(inner, Some(ip4), Some(ip6), now_s),
        (Ok(ip4), Err(_)) => publish_ip(inner, Some(ip4), None, now_s),
        (Err(_), Ok(ip6)) => publish_ip(inner, None, Some(ip6), now_s),
        (Err(reason), Err(_)) => {
            let retry_at = retry_deadline(now_s, None);
            inner.update_snapshot(|s| {
                s.public_ip_state = SourceState::Failed { reason, retry_at };
            });
            inner.notify_stale();
        }
    }
}

fn publish_ip(inner: &Inner, ipv4: Option<Ipv4Addr>, ipv6: Option<Ipv6Addr>, now_s: i64) {
    inner.update_snapshot(|s| {
        s.public_ip = Some(PublicIpAnswer {
            ipv4,
            ipv6,
            checked_at: now_s,
        });
        s.public_ip_state = SourceState::Idle;
    });
    inner.notify_stale();
}

fn fetch_ip_family<T>(
    inner: &Inner,
    proxy: &ProxyChoice,
    primary_url: &str,
    fallback_url: &str,
    parse: fn(&[u8]) -> Result<T, RatesReason>,
) -> Result<T, RatesReason> {
    match fetch_one_ip(inner, proxy, "icanhazip", primary_url, parse) {
        Ok(addr) => Ok(addr),
        Err(first_err) => {
            if inner.gate.is_closing() {
                return Err(first_err);
            }
            if should_fallback_ip(first_err) {
                fetch_one_ip(inner, proxy, "ipify", fallback_url, parse).or(Err(first_err))
            } else {
                Err(first_err)
            }
        }
    }
}

fn should_fallback_ip(reason: RatesReason) -> bool {
    matches!(
        reason,
        RatesReason::Offline | RatesReason::Limited | RatesReason::Server
    )
}

fn fetch_one_ip<T>(
    inner: &Inner,
    proxy: &ProxyChoice,
    source_name: &str,
    url: &str,
    parse: fn(&[u8]) -> Result<T, RatesReason>,
) -> Result<T, RatesReason> {
    inner.stats.requests_sent.fetch_add(1, Ordering::Relaxed);
    let started = Instant::now();
    let resp = inner
        .transport
        .get(url, "text/plain", None, proxy, ip_body_cap());
    let elapsed_ms = started.elapsed().as_millis();
    match resp {
        Ok(r) if r.status == 200 => match parse(&r.body) {
            Ok(addr) => {
                debug!(
                    target: "flash::rates",
                    source = source_name,
                    status = 200_u16,
                    duration_ms = elapsed_ms,
                    "ip fetch ok"
                );
                Ok(addr)
            }
            Err(reason) => Err(reason),
        },
        Ok(r) => {
            let reason = classify_http_status(r.status, false);
            debug!(
                target: "flash::rates",
                source = source_name,
                status = r.status,
                duration_ms = elapsed_ms,
                reason = ?reason,
                "ip fetch failed"
            );
            Err(reason)
        }
        Err(reason) => {
            debug!(
                target: "flash::rates",
                source = source_name,
                duration_ms = elapsed_ms,
                reason = ?reason,
                "ip fetch error"
            );
            Err(reason)
        }
    }
}

fn classify_http_status(status: u16, with_key: bool) -> RatesReason {
    match status {
        401 if with_key => RatesReason::KeyRejected,
        403 => RatesReason::Blocked,
        429 => RatesReason::Limited,
        _ => RatesReason::Server,
    }
}
