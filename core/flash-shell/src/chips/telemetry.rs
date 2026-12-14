//! The arithmetic behind the telemetry and network chips: CPU load from two readings of the
//! system's idle, kernel and user times, and throughput from two byte counts. Pure, tested on every
//! OS; the readings themselves come from Windows.

/// One reading of the system times in 100 ns ticks; kernel time includes idle time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Times {
    /// Idle time.
    pub idle: u64,
    /// Kernel time (idle included).
    pub kernel: u64,
    /// User time.
    pub user: u64,
}

/// The CPU load between two readings, 0..1 (`None` when no time passed or the counters went back).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a load shown as a whole percentage"
)]
pub fn cpu_load(before: Times, now: Times) -> Option<f32> {
    let idle = now.idle.checked_sub(before.idle)?;
    let kernel = now.kernel.checked_sub(before.kernel)?;
    let user = now.user.checked_sub(before.user)?;
    let total = kernel.checked_add(user)?;
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle);
    Some((busy as f64 / total as f64).clamp(0.0, 1.0) as f32)
}

/// Bytes per second from byte counters read `millis` apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meter {
    last: Option<(u64, u64)>,
}

/// Received and sent bytes per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rates {
    /// Received.
    pub rx: u64,
    /// Sent.
    pub tx: u64,
}

impl Meter {
    /// Takes the counters (`rx`, `tx`) read `millis` after the last ones; the first reading, a
    /// zero interval or a counter that went back (an adapter reset) gives zero.
    pub fn feed(&mut self, rx: u64, tx: u64, millis: u64) -> Rates {
        let rates = match self.last {
            Some((prx, ptx)) if millis > 0 => Rates {
                rx: rx.saturating_sub(prx).saturating_mul(1000) / millis,
                tx: tx.saturating_sub(ptx).saturating_mul(1000) / millis,
            },
            _ => Rates::default(),
        };
        let reset = self.last.is_some_and(|(prx, ptx)| rx < prx || tx < ptx);
        self.last = Some((rx, tx));
        if reset { Rates::default() } else { rates }
    }
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod tests;
