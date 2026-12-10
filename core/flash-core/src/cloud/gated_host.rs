//! Host services wrapper that refuses every call once its owner closes.
//!
//! OAuth revocations and authorizations and calendar requests run on threads that may outlive
//! `flash_core_free`, while the app frees its host callbacks right after that call returns. Every
//! host call of those services passes through this wrapper, so closing can wait for the one call
//! already running (a keychain read, never the network) and refuse all later ones.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::sync::lock;

struct HostCalls {
    is_closed: bool,
    in_flight: usize,
}

/// [`HostServices`] forwarding to the app's callbacks until [`GatedHost::close_and_drain`].
pub(crate) struct GatedHost {
    inner: Arc<dyn HostServices>,
    calls: Mutex<HostCalls>,
    drained: Condvar,
}

/// Host calls admitted together by [`GatedHost::hold`], counted as one running call.
pub(crate) struct HeldHost<'a> {
    inner: &'a dyn HostServices,
    _call: CallGuard<'a>,
}

impl HostServices for HeldHost<'_> {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        self.inner.secret_read(key)
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.inner.secret_write(key, value)
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.inner.secret_delete(key)
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        self.inner.proxy_read()
    }
}

struct CallGuard<'a> {
    gate: &'a GatedHost,
}

impl Drop for CallGuard<'_> {
    fn drop(&mut self) {
        let mut calls = lock(&self.gate.calls);
        calls.in_flight = calls.in_flight.saturating_sub(1);
        if calls.in_flight == 0 {
            self.gate.drained.notify_all();
        }
    }
}

impl GatedHost {
    pub(crate) fn new(inner: Arc<dyn HostServices>) -> Self {
        Self {
            inner,
            calls: Mutex::new(HostCalls {
                is_closed: false,
                in_flight: 0,
            }),
            drained: Condvar::new(),
        }
    }

    fn enter(&self) -> Option<CallGuard<'_>> {
        let mut calls = lock(&self.calls);
        if calls.is_closed {
            return None;
        }
        calls.in_flight = calls.in_flight.saturating_add(1);
        Some(CallGuard { gate: self })
    }

    /// Admits a run of host calls that must not be cut in two, such as a value written as several
    /// keychain items: closing either waits for the whole run or refuses it before its first
    /// call. `None` once closing began. The run makes host calls only and never waits on the
    /// network, since closing waits for it.
    pub(crate) fn hold(&self) -> Option<HeldHost<'_>> {
        let call = self.enter()?;
        Some(HeldHost {
            inner: self.inner.as_ref(),
            _call: call,
        })
    }

    /// Refuses every later call and waits for the calls already running. The wait has no bound
    /// on purpose: the app may free its callbacks as soon as the core is freed, so returning
    /// while one still runs would let it run on freed memory. A host call never waits for the
    /// network, so neither does this.
    pub(crate) fn close_and_drain(&self) {
        let mut calls = lock(&self.calls);
        calls.is_closed = true;
        let _drained = self
            .drained
            .wait_while(calls, |c| c.in_flight > 0)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

// A refused call reports a plain failure, never "not found": a missing token reads as an expired
// grant, and shutdown must not make a live grant look expired and drop it.
impl HostServices for GatedHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        let Some(_call) = self.enter() else {
            return SecretReadResult::Failed(0);
        };
        self.inner.secret_read(key)
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        let Some(_call) = self.enter() else {
            return Err((HostStatus::Failed, 0));
        };
        self.inner.secret_write(key, value)
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        let Some(_call) = self.enter() else {
            return Err((HostStatus::Failed, 0));
        };
        self.inner.secret_delete(key)
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        let Some(_call) = self.enter() else {
            return Err((HostStatus::Failed, 0));
        };
        self.inner.proxy_read()
    }
}
