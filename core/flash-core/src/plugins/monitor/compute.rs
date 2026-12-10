//! Rate computation and human-readable formatting for System Monitor samples.

use crate::abi_monitor::{
    MONITOR_FLAG_CHARGED, MONITOR_FLAG_CHARGING, MONITOR_FLAG_HAS_BATTERY, MONITOR_FLAG_HAS_DISK,
    MONITOR_FLAG_ON_POWER,
};
use crate::plugins::processes::format_memory_bytes;
use crate::plugins::timers::state::format_duration_words;

const DEC_KB: u64 = 1_000;
const DEC_MB: u64 = 1_000 * DEC_KB;
const DEC_GB: u64 = 1_000 * DEC_MB;
const DEC_TB: u64 = 1_000 * DEC_GB;

const BIN_KB: u64 = 1024;
const BIN_MB: u64 = 1024 * BIN_KB;
const BIN_GB: u64 = 1024 * BIN_MB;
const BIN_TB: u64 = 1024 * BIN_GB;

const NS_PER_SEC: u128 = 1_000_000_000;

/// Raw cumulative system counters fed by the native app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorSample {
    /// `MONITOR_FLAG_*` bits.
    pub flags: u32,
    /// Monotonic timestamp in nanoseconds; only differences are used.
    pub taken_at_ns: u64,
    /// Cumulative busy CPU ticks (user + system + nice).
    pub cpu_busy_ticks: u64,
    /// Cumulative total CPU ticks (busy + idle).
    pub cpu_total_ticks: u64,
    /// Physical memory total in bytes.
    pub memory_total_bytes: u64,
    /// Physical memory used in bytes.
    pub memory_used_bytes: u64,
    /// Startup volume total capacity in bytes.
    pub disk_total_bytes: u64,
    /// Startup volume available capacity in bytes.
    pub disk_available_bytes: u64,
    /// Cumulative received bytes over up physical interfaces.
    pub net_received_bytes: u64,
    /// Cumulative sent bytes over up physical interfaces.
    pub net_sent_bytes: u64,
    /// Logical CPU count.
    pub cpu_count: u32,
    /// Battery percentage (0-100).
    pub battery_percent: u32,
    /// Minutes to full (charging) or to empty (on battery); `-1` when unknown.
    pub battery_minutes: i32,
    /// Startup volume display name; may be empty.
    pub disk_name: String,
}

impl MonitorSample {
    /// True when the startup volume fields are populated.
    #[must_use]
    pub const fn has_disk(&self) -> bool {
        self.flags & MONITOR_FLAG_HAS_DISK != 0
    }

    /// True when an internal battery is present.
    #[must_use]
    pub const fn has_battery(&self) -> bool {
        self.flags & MONITOR_FLAG_HAS_BATTERY != 0
    }
}

/// Previously computed CPU and network rates kept across counter wraps or resets.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ComputedRates {
    /// Last valid CPU usage percentage (0-100).
    pub cpu_percent: Option<u32>,
    /// Last valid network bytes per second `(received, sent)`.
    pub net_bytes_per_sec: Option<(u64, u64)>,
}

/// Updates `prev_rates` from `(prev, curr)` samples.
///
/// Counter decreases (32-bit tick wraps, sleep, interface resets) keep the previous computed value
/// while allowing the new sample to become the next baseline.
#[must_use]
pub fn compute_rates(
    prev: Option<&MonitorSample>,
    curr: &MonitorSample,
    prev_rates: ComputedRates,
) -> (ComputedRates, u64) {
    let Some(prev) = prev else {
        return (ComputedRates::default(), 0);
    };
    let mut resets = 0_u64;

    let cpu_percent = if curr.cpu_busy_ticks >= prev.cpu_busy_ticks
        && curr.cpu_total_ticks >= prev.cpu_total_ticks
    {
        let d_busy = u128::from(curr.cpu_busy_ticks - prev.cpu_busy_ticks);
        let d_total = u128::from(curr.cpu_total_ticks - prev.cpu_total_ticks);
        d_busy
            .saturating_mul(100)
            .saturating_add(d_total / 2)
            .checked_div(d_total)
            .map_or(prev_rates.cpu_percent, |pct| {
                Some(u32::try_from(pct.min(100)).unwrap_or(100))
            })
    } else {
        resets += 1;
        prev_rates.cpu_percent
    };

    let dt_ns = u128::from(curr.taken_at_ns.saturating_sub(prev.taken_at_ns));
    let net_bytes_per_sec = if dt_ns > 0
        && curr.net_received_bytes >= prev.net_received_bytes
        && curr.net_sent_bytes >= prev.net_sent_bytes
    {
        let d_rx = u128::from(curr.net_received_bytes - prev.net_received_bytes);
        let d_tx = u128::from(curr.net_sent_bytes - prev.net_sent_bytes);
        let rx_rate = u64::try_from((d_rx.saturating_mul(NS_PER_SEC) + dt_ns / 2) / dt_ns)
            .unwrap_or(u64::MAX);
        let tx_rate = u64::try_from((d_tx.saturating_mul(NS_PER_SEC) + dt_ns / 2) / dt_ns)
            .unwrap_or(u64::MAX);
        Some((rx_rate, tx_rate))
    } else {
        if curr.net_received_bytes < prev.net_received_bytes
            || curr.net_sent_bytes < prev.net_sent_bytes
        {
            resets += 1;
        }
        prev_rates.net_bytes_per_sec
    };

    (
        ComputedRates {
            cpu_percent,
            net_bytes_per_sec,
        },
        resets,
    )
}

/// Formats CPU core count (`"10 cores"`, `"1 core"`).
#[must_use]
pub fn format_cpu_subtitle(cpu_count: u32) -> String {
    if cpu_count == 1 {
        "1 core".to_owned()
    } else {
        format!("{cpu_count} cores")
    }
}

/// Formats memory accessory (`"11.2 GB of 16 GB"`) and subtitle (`"70 % used"`).
#[must_use]
pub fn format_memory(used_bytes: u64, total_bytes: u64) -> (String, String) {
    let accessory = format!(
        "{} of {}",
        format_memory_bytes(used_bytes),
        format_memory_bytes(total_bytes)
    );
    let pct = if total_bytes == 0 {
        0
    } else {
        let num = u128::from(used_bytes).saturating_mul(100) + u128::from(total_bytes) / 2;
        (num / u128::from(total_bytes)).min(100)
    };
    (accessory, format!("{pct} % used"))
}

/// Formats a byte capacity using decimal units (base 1000) when `decimal` is true, or binary
/// units (base 1024) when false.
#[must_use]
pub fn format_disk_bytes(bytes: u64, decimal: bool) -> String {
    let (kb, mb, gb, tb) = if decimal {
        (DEC_KB, DEC_MB, DEC_GB, DEC_TB)
    } else {
        (BIN_KB, BIN_MB, BIN_GB, BIN_TB)
    };
    if bytes >= tb {
        format_scaled(bytes, tb, "TB")
    } else if bytes >= gb {
        format_scaled(bytes, gb, "GB")
    } else if bytes >= mb {
        format_scaled(bytes, mb, "MB")
    } else if bytes >= kb {
        let k = (bytes + kb / 2) / kb;
        format!("{k} KB")
    } else {
        format!("{bytes} B")
    }
}

/// Formats a byte size with one decimal place below 10 units and whole units at or above 10.
fn format_scaled(bytes: u64, unit: u64, suffix: &str) -> String {
    let tenths = (u128::from(bytes).saturating_mul(10) + u128::from(unit) / 2) / u128::from(unit);
    if tenths < 100 {
        let whole = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{whole} {suffix}")
        } else {
            format!("{whole}.{frac} {suffix}")
        }
    } else {
        let whole = (u128::from(bytes) + u128::from(unit) / 2) / u128::from(unit);
        format!("{whole} {suffix}")
    }
}

/// Formats disk accessory (`"212 GB free"`) and subtitle (`"Macintosh HD · 494 GB"`) using the
/// current OS's file-manager unit base (decimal on macOS, binary on Windows).
#[must_use]
pub fn format_disk(available_bytes: u64, total_bytes: u64, name: &str) -> (String, String) {
    let decimal = !cfg!(windows);
    format_disk_with_base(available_bytes, total_bytes, name, decimal)
}

/// Formats disk accessory and subtitle with an explicit decimal/binary unit base.
#[must_use]
pub fn format_disk_with_base(
    available_bytes: u64,
    total_bytes: u64,
    name: &str,
    decimal: bool,
) -> (String, String) {
    let avail = format_disk_bytes(available_bytes, decimal);
    let total = format_disk_bytes(total_bytes, decimal);
    let accessory = format!("{avail} free");
    let subtitle = if name.is_empty() {
        total
    } else {
        format!("{name} \u{00b7} {total}")
    };
    (accessory, subtitle)
}

/// Formats a single decimal network rate (`"0 KB/s"`, `"85 KB/s"`, `"1.2 MB/s"`, `"1.0 GB/s"`).
#[must_use]
pub fn format_rate_decimal(bytes_per_sec: u64) -> String {
    if bytes_per_sec >= DEC_GB {
        format_rate_scaled(bytes_per_sec, DEC_GB, "GB/s")
    } else if bytes_per_sec >= DEC_MB {
        format_rate_scaled(bytes_per_sec, DEC_MB, "MB/s")
    } else {
        let kb = (bytes_per_sec + DEC_KB / 2) / DEC_KB;
        format!("{kb} KB/s")
    }
}

fn format_rate_scaled(bytes_per_sec: u64, unit: u64, suffix: &str) -> String {
    let tenths =
        (u128::from(bytes_per_sec).saturating_mul(10) + u128::from(unit) / 2) / u128::from(unit);
    if tenths < 100 {
        let whole = tenths / 10;
        let frac = tenths % 10;
        format!("{whole}.{frac} {suffix}")
    } else {
        let whole = (u128::from(bytes_per_sec) + u128::from(unit) / 2) / u128::from(unit);
        format!("{whole} {suffix}")
    }
}

/// Formats combined network throughput (`"↓ 1.2 MB/s ↑ 85 KB/s"`).
#[must_use]
pub fn format_network_rates(rx_bps: u64, tx_bps: u64) -> String {
    format!(
        "\u{2193} {} \u{2191} {}",
        format_rate_decimal(rx_bps),
        format_rate_decimal(tx_bps)
    )
}

/// Formats the battery subtitle from power/charging flags and remaining minutes.
#[must_use]
pub fn format_battery_subtitle(flags: u32, minutes: i32) -> String {
    let on_power = flags & MONITOR_FLAG_ON_POWER != 0;
    let charging = flags & MONITOR_FLAG_CHARGING != 0;
    let charged = flags & MONITOR_FLAG_CHARGED != 0;

    if charging {
        if minutes >= 0 {
            let dur = format_duration_words(i64::from(minutes) * 60_000);
            format!("Charging \u{00b7} {dur} to full")
        } else {
            "Charging".to_owned()
        }
    } else if on_power {
        if charged {
            "Fully charged".to_owned()
        } else {
            "On power adapter".to_owned()
        }
    } else if minutes >= 0 {
        let dur = format_duration_words(i64::from(minutes) * 60_000);
        format!("On battery \u{00b7} {dur} left")
    } else {
        "On battery \u{00b7} calculating time left".to_owned()
    }
}
