//! `net.transfer` validation, sliding 60-second byte budget, and dispatch execution.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flash_plugin_protocol::capability::{NetTransferParams, NetTransferResult};
use flash_plugin_protocol::limits::{NET_TOTAL_MS, TRANSFER_BYTES_MAX, TRANSFER_BYTES_PER_MINUTE};
use serde_json::{Value, json};

use crate::CapError;
use crate::budget::CapClock;
use crate::service::Fetch;

const WINDOW_MS: u64 = 60_000;

/// Rolling 60-second byte budget across all `net.transfer` calls per plugin process.
pub struct TransferBudget {
    clock: Arc<dyn CapClock>,
    cap_bytes: u64,
    events: VecDeque<(u64, u64)>,
    used: u64,
    reserved: u64,
}

impl TransferBudget {
    /// Creates a rolling-minute budget enforcing `TRANSFER_BYTES_PER_MINUTE`.
    #[must_use]
    pub fn new(clock: Arc<dyn CapClock>) -> Self {
        Self::with_cap(clock, TRANSFER_BYTES_PER_MINUTE)
    }

    /// Creates a rolling-minute budget with an explicit byte limit (for unit tests).
    #[must_use]
    pub fn with_cap(clock: Arc<dyn CapClock>, cap_bytes: u64) -> Self {
        TransferBudget {
            clock,
            cap_bytes,
            events: VecDeque::new(),
            used: 0,
            reserved: 0,
        }
    }

    /// Reserves `requested` bytes if adding them keeps the 60-second window within `cap_bytes`.
    pub fn reserve(&mut self, requested: u64) -> Result<u64, CapError> {
        let now = self.clock.now_ms();
        self.evict_expired(now);
        let committed = self.used.saturating_add(self.reserved);
        if (requested == 0 && committed >= self.cap_bytes)
            || committed.saturating_add(requested) > self.cap_bytes
        {
            return Err(CapError::quota("transfer minute byte budget exceeded"));
        }
        self.reserved = self.reserved.saturating_add(requested);
        Ok(requested)
    }

    /// Releases `reserved` bytes and records `actual_bytes` transferred at the current clock time.
    pub fn finish(&mut self, reserved: u64, actual_bytes: u64) {
        self.reserved = self.reserved.saturating_sub(reserved);
        let now = self.clock.now_ms();
        self.evict_expired(now);
        if actual_bytes > 0 {
            self.used = self.used.saturating_add(actual_bytes);
            self.events.push_back((now, actual_bytes));
        }
    }

    /// Returns bytes currently accounted for inside the active 60-second window.
    #[must_use]
    pub fn used_in_window(&mut self) -> u64 {
        let now = self.clock.now_ms();
        self.evict_expired(now);
        self.used
    }

    fn evict_expired(&mut self, now_ms: u64) {
        while let Some(&(ts_ms, bytes)) = self.events.front() {
            if now_ms.saturating_sub(ts_ms) >= WINDOW_MS {
                self.events.pop_front();
                self.used = self.used.saturating_sub(bytes);
            } else {
                break;
            }
        }
    }
}

/// Parses and range-checks `net.transfer` request parameters.
pub(crate) fn parse_transfer_params(
    params_json: Option<&str>,
) -> Result<NetTransferParams, CapError> {
    let raw = params_json.ok_or_else(|| CapError::invalid_params("missing params"))?;
    let params: NetTransferParams = serde_json::from_str(raw)
        .map_err(|_| CapError::invalid_params("invalid net.transfer params"))?;
    if params.bytes > TRANSFER_BYTES_MAX {
        return Err(CapError::quota("transfer bytes exceed limit"));
    }
    if params.max_ms == 0 {
        return Err(CapError::invalid_params("maxMs must be positive"));
    }
    if u64::from(params.max_ms) > NET_TOTAL_MS {
        return Err(CapError::quota("transfer maxMs exceeds limit"));
    }
    Ok(params)
}

/// Executes one `net.transfer` request after verifying `allow_measure` and reserving byte budget.
pub(crate) fn run_transfer(
    plugin_id: &str,
    allow_measure: bool,
    declared_hosts: &[String],
    fetch: &dyn Fetch,
    budget: &Mutex<TransferBudget>,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    if !allow_measure {
        return Err(CapError::denied("permissions.measure required"));
    }
    let params = parse_transfer_params(params_json)?;
    let reserved = {
        let mut guard = budget
            .lock()
            .map_err(|_| CapError::internal("transfer budget lock poisoned"))?;
        guard.reserve(params.bytes)?
    };
    let billed = AtomicU64::new(0);
    let outcome: Result<NetTransferResult, CapError> =
        fetch.transfer_counted(plugin_id, params, declared_hosts, &billed);
    let actual_bytes = billed
        .load(Ordering::Acquire)
        .max(outcome.as_ref().map_or(0, |r| r.bytes));
    if let Ok(mut guard) = budget.lock() {
        guard.finish(reserved, actual_bytes);
    }
    let result = outcome?;
    Ok(serde_json::to_value(result).unwrap_or_else(|_| json!({})))
}

/// Runs `net.transfer` on a worker thread and formats the final `CapResponse`.
pub(crate) fn run_transfer_response(
    id: flash_plugin_protocol::capability::CapId,
    plugin_id: &str,
    allow_measure: bool,
    declared_hosts: &[String],
    fetch: &dyn Fetch,
    budget: &Mutex<TransferBudget>,
    params_json: Option<&str>,
) -> flash_plugin_protocol::capability::CapResponse {
    match run_transfer(
        plugin_id,
        allow_measure,
        declared_hosts,
        fetch,
        budget,
        params_json,
    ) {
        Ok(val) => flash_plugin_protocol::capability::CapResponse::ok(id, val),
        Err(e) => flash_plugin_protocol::capability::CapResponse::err(id, e.code, e.message),
    }
}
