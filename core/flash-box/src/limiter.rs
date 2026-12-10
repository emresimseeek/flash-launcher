//! Store `ResourceLimiter` that sums linear memory across every memory in the instance.
//!
//! `StoreLimitsBuilder::memory_size` applies per linear memory individually, so a multi-memory
//! guest could exceed the cap. Returning `Err` from `memory_growing` raises a trap, which counts
//! as a plugin crash.

use wasmtime::ResourceLimiter;

const MAX_INSTANCES: usize = 64;
const MAX_TABLES: usize = 64;
const MAX_MEMORIES: usize = 8;
const MAX_TABLE_ELEMENTS: usize = 100_000;

/// Enforces a single total byte cap across all linear memories of a store.
#[derive(Debug)]
pub struct SumMemoryLimiter {
    max_bytes: usize,
    total_bytes: usize,
    total_table_elements: usize,
}

impl SumMemoryLimiter {
    /// Creates a limiter with a total linear memory cap of `memory_mib` MiB.
    #[must_use]
    pub fn new(memory_mib: usize) -> Self {
        SumMemoryLimiter {
            max_bytes: memory_mib.saturating_mul(1024 * 1024),
            total_bytes: 0,
            total_table_elements: 0,
        }
    }

    /// Current summed linear memory bytes tracked by this limiter.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }
}

impl ResourceLimiter for SumMemoryLimiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if let Some(max) = maximum
            && desired > max
        {
            return Err(wasmtime::format_err!("memory growth exceeds declared max"));
        }
        let delta = desired.saturating_sub(current);
        let next = self.total_bytes.saturating_add(delta);
        if next > self.max_bytes {
            return Err(wasmtime::format_err!("guest memory cap exceeded"));
        }
        self.total_bytes = next;
        Ok(true)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if let Some(max) = maximum
            && desired > max
        {
            return Err(wasmtime::format_err!("table growth exceeds declared max"));
        }
        let delta = desired.saturating_sub(current);
        let next = self.total_table_elements.saturating_add(delta);
        if next > MAX_TABLE_ELEMENTS {
            return Err(wasmtime::format_err!("guest table cap exceeded"));
        }
        self.total_table_elements = next;
        Ok(true)
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_growth_across_multiple_linear_memories_and_traps_past_cap() {
        let mut limiter = SumMemoryLimiter::new(2);
        // Memory A grows to 1 MiB.
        assert!(limiter.memory_growing(0, 1024 * 1024, None).unwrap());
        // Memory B grows to 1 MiB -> total 2 MiB (at cap).
        assert!(limiter.memory_growing(0, 1024 * 1024, None).unwrap());
        assert_eq!(limiter.total_bytes(), 2 * 1024 * 1024);
        // Either memory growing by 1 more page traps (Err).
        assert!(
            limiter
                .memory_growing(1024 * 1024, 1024 * 1024 + 65536, None)
                .is_err()
        );
    }
}
