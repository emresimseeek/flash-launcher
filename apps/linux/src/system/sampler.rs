//! Reads raw system counters from `/proc`, `/sys`, and GIO filesystem info (zero `unsafe`).

use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use flash_core::abi_monitor::{
    MONITOR_FLAG_CHARGED, MONITOR_FLAG_CHARGING, MONITOR_FLAG_HAS_BATTERY, MONITOR_FLAG_HAS_DISK,
    MONITOR_FLAG_ON_POWER,
};
use flash_core::plugins::monitor::MonitorSample;
use gtk4::gio::{self, prelude::FileExt};

/// Optional CPU / package temperature reading from `/sys/class/hwmon`.
#[derive(Debug, Clone, PartialEq)]
pub struct TemperatureReading {
    pub label: String,
    pub celsius: f64,
}

/// Live computed summary emitted alongside each raw sample for Bento cards and tray readout.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorBentoSnapshot {
    pub cpu_percent: Option<f64>,
    pub cpu_cores: u32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub net_rx_bytes_per_sec: Option<f64>,
    pub net_tx_bytes_per_sec: Option<f64>,
    pub has_battery: bool,
    pub battery_percent: u32,
    pub battery_on_power: bool,
    pub battery_charging: bool,
    pub has_disk: bool,
    pub disk_available_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_name: String,
    pub temperature: Option<TemperatureReading>,
}

impl MonitorBentoSnapshot {
    pub fn from_samples(
        prev: Option<&MonitorSample>,
        curr: &MonitorSample,
        temperature: Option<TemperatureReading>,
    ) -> Self {
        let mut cpu_percent = None;
        let mut net_rx_bytes_per_sec = None;
        let mut net_tx_bytes_per_sec = None;
        if let Some(prev) = prev {
            if curr.cpu_busy_ticks >= prev.cpu_busy_ticks
                && curr.cpu_total_ticks > prev.cpu_total_ticks
            {
                let d_busy = (curr.cpu_busy_ticks - prev.cpu_busy_ticks) as f64;
                let d_total = (curr.cpu_total_ticks - prev.cpu_total_ticks) as f64;
                cpu_percent = Some(((d_busy / d_total) * 100.0).clamp(0.0, 100.0));
            }
            if curr.taken_at_ns > prev.taken_at_ns
                && curr.net_received_bytes >= prev.net_received_bytes
                && curr.net_sent_bytes >= prev.net_sent_bytes
            {
                let dt = (curr.taken_at_ns - prev.taken_at_ns) as f64 / 1_000_000_000.0;
                if dt > 0.0 {
                    net_rx_bytes_per_sec =
                        Some((curr.net_received_bytes - prev.net_received_bytes) as f64 / dt);
                    net_tx_bytes_per_sec =
                        Some((curr.net_sent_bytes - prev.net_sent_bytes) as f64 / dt);
                }
            }
        }
        Self {
            cpu_percent,
            cpu_cores: curr.cpu_count,
            memory_used_bytes: curr.memory_used_bytes,
            memory_total_bytes: curr.memory_total_bytes,
            net_rx_bytes_per_sec,
            net_tx_bytes_per_sec,
            has_battery: curr.flags & MONITOR_FLAG_HAS_BATTERY != 0,
            battery_percent: curr.battery_percent,
            battery_on_power: curr.flags & MONITOR_FLAG_ON_POWER != 0,
            battery_charging: curr.flags & MONITOR_FLAG_CHARGING != 0,
            has_disk: curr.flags & MONITOR_FLAG_HAS_DISK != 0,
            disk_available_bytes: curr.disk_available_bytes,
            disk_total_bytes: curr.disk_total_bytes,
            disk_name: curr.disk_name.clone(),
            temperature,
        }
    }

    pub fn memory_percent(&self) -> f64 {
        if self.memory_total_bytes == 0 {
            0.0
        } else {
            ((self.memory_used_bytes as f64 / self.memory_total_bytes as f64) * 100.0)
                .clamp(0.0, 100.0)
        }
    }

    pub fn is_high_load(&self) -> bool {
        // `MenuBarMonitorMetrics.highLoadThresholdPercent` = 85.0.
        const THRESHOLD: f64 = 85.0;
        self.cpu_percent.is_some_and(|c| c >= THRESHOLD) || self.memory_percent() >= THRESHOLD
    }

    pub fn compact_summary(&self) -> String {
        let cpu = self
            .cpu_percent
            .map_or_else(|| "--".to_owned(), |c| format!("{}%", c.round() as u32));
        let mem = format!("{}%", self.memory_percent().round() as u32);
        let mut s = format!("CPU {cpu} \u{00B7} RAM {mem}");
        if let Some(rx) = self.net_rx_bytes_per_sec {
            s.push_str(&format!(" \u{00B7} \u{2193}{}", format_compact_rate(rx)));
        }
        if let Some(ref t) = self.temperature {
            s.push_str(&format!(" \u{00B7} {:.0}\u{00B0}C", t.celsius));
        }
        if self.is_high_load() {
            s.push_str(" (High Load)");
        }
        s
    }
}

pub fn format_compact_rate(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0K".to_owned();
    }
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * KIB;
    const GIB: f64 = 1024.0 * MIB;
    if bytes_per_sec < MIB {
        format!("{}K", (bytes_per_sec / KIB).round() as u64)
    } else if bytes_per_sec < GIB {
        format!("{:.1}M", bytes_per_sec / MIB)
    } else {
        format!("{:.1}G", bytes_per_sec / GIB)
    }
}

fn epoch_start() -> &'static Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now)
}

fn monotonic_ns() -> u64 {
    (epoch_start().elapsed().as_nanos().min(u128::from(u64::MAX)) as u64).max(1)
}

/// Cached slow fields (disk + battery + temp) refreshed every `slow_every` ticks.
#[derive(Default)]
pub struct LinuxSystemSampler {
    cpu_count: u32,
    last_disk: Option<(u64, u64, String)>,
    last_battery: Option<BatteryState>,
    last_temp: Option<TemperatureReading>,
    last_ts_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BatteryState {
    percent: u32,
    minutes: i32,
    on_power: bool,
    charging: bool,
    charged: bool,
}

impl LinuxSystemSampler {
    pub fn new() -> Self {
        let cpu_count = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
        Self {
            cpu_count,
            ..Default::default()
        }
    }

    pub fn sample(&mut self, include_slow: bool) -> (MonitorSample, Option<TemperatureReading>) {
        let (busy, total) = read_proc_stat(Path::new("/proc/stat")).unwrap_or((0, 0));
        let (mem_total, mem_used) = read_proc_meminfo(Path::new("/proc/meminfo")).unwrap_or((0, 0));
        let (net_rx, net_tx) =
            read_proc_net_dev(Path::new("/proc/net/dev"), Path::new("/sys/class/net"))
                .unwrap_or((0, 0));

        if include_slow || self.last_disk.is_none() {
            self.last_disk = read_root_disk();
            self.last_battery = read_battery(Path::new("/sys/class/power_supply"));
            self.last_temp = read_cpu_temperature(Path::new("/sys/class/hwmon"));
        }

        let mut flags = 0u32;
        let (disk_total_bytes, disk_available_bytes, disk_name) = match &self.last_disk {
            Some((total_b, avail_b, name)) => {
                flags |= MONITOR_FLAG_HAS_DISK;
                (*total_b, (*avail_b).min(*total_b), name.clone())
            }
            None => (0, 0, String::new()),
        };

        let (battery_percent, battery_minutes) = match self.last_battery {
            Some(bat) => {
                flags |= MONITOR_FLAG_HAS_BATTERY;
                if bat.on_power {
                    flags |= MONITOR_FLAG_ON_POWER;
                }
                if bat.charging {
                    flags |= MONITOR_FLAG_CHARGING;
                }
                if bat.charged {
                    flags |= MONITOR_FLAG_CHARGED;
                }
                (bat.percent.min(100), bat.minutes)
            }
            None => (0, -1),
        };

        let mut ts = monotonic_ns();
        if ts <= self.last_ts_ns {
            ts = self.last_ts_ns.saturating_add(1);
        }
        self.last_ts_ns = ts;

        let sample = MonitorSample {
            flags,
            taken_at_ns: ts,
            cpu_busy_ticks: busy,
            cpu_total_ticks: total,
            memory_total_bytes: mem_total,
            memory_used_bytes: mem_used.min(mem_total),
            disk_total_bytes,
            disk_available_bytes,
            net_received_bytes: net_rx,
            net_sent_bytes: net_tx,
            cpu_count: self.cpu_count,
            battery_percent,
            battery_minutes,
            disk_name,
        };
        (sample, self.last_temp.clone())
    }
}

/// Parses aggregate `cpu` line from `/proc/stat`: returns `(busy_ticks, total_ticks)`.
pub fn parse_proc_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let mut vals = line
        .split_whitespace()
        .skip(1)
        .filter_map(|t| t.parse::<u64>().ok());
    let user = vals.next()?;
    let nice = vals.next().unwrap_or(0);
    let system = vals.next().unwrap_or(0);
    let idle = vals.next().unwrap_or(0);
    let iowait = vals.next().unwrap_or(0);
    let irq = vals.next().unwrap_or(0);
    let softirq = vals.next().unwrap_or(0);
    let steal = vals.next().unwrap_or(0);
    let busy = user
        .saturating_add(nice)
        .saturating_add(system)
        .saturating_add(irq)
        .saturating_add(softirq)
        .saturating_add(steal);
    let total = busy.saturating_add(idle).saturating_add(iowait);
    Some((busy, total))
}

fn read_proc_stat(path: &Path) -> Option<(u64, u64)> {
    let text = fs::read_to_string(path).ok()?;
    parse_proc_stat(&text)
}

/// Parses `/proc/meminfo`: returns `(total_bytes, used_bytes)` using `MemAvailable`.
pub fn parse_proc_meminfo(text: &str) -> Option<(u64, u64)> {
    let mut total_kib: Option<u64> = None;
    let mut avail_kib: Option<u64> = None;
    let mut free_kib: Option<u64> = None;
    let mut buffers_kib = 0u64;
    let mut cached_kib = 0u64;

    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(val) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total_kib = Some(val),
            "MemAvailable:" => avail_kib = Some(val),
            "MemFree:" => free_kib = Some(val),
            "Buffers:" => buffers_kib = val,
            "Cached:" => cached_kib = val,
            _ => {}
        }
    }

    let total = total_kib?.saturating_mul(1024);
    let available = avail_kib
        .or_else(|| free_kib.map(|f| f.saturating_add(buffers_kib).saturating_add(cached_kib)))
        .unwrap_or(0)
        .saturating_mul(1024)
        .min(total);
    Some((total, total.saturating_sub(available)))
}

fn read_proc_meminfo(path: &Path) -> Option<(u64, u64)> {
    let text = fs::read_to_string(path).ok()?;
    parse_proc_meminfo(&text)
}

/// Parses `/proc/net/dev` summing `(rx_bytes, tx_bytes)` over up physical interfaces.
pub fn parse_proc_net_dev(text: &str, is_counted: impl Fn(&str) -> bool) -> (u64, u64) {
    let mut rx_total = 0u64;
    let mut tx_total = 0u64;
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = name.trim();
        if iface == "lo" || !is_counted(iface) {
            continue;
        }
        let mut cols = rest.split_whitespace();
        let rx = cols.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        // Columns after rx_bytes: 7 rx fields, then tx_bytes at index 8 (7th after rx).
        let tx = cols.nth(7).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        rx_total = rx_total.saturating_add(rx);
        tx_total = tx_total.saturating_add(tx);
    }
    (rx_total, tx_total)
}

fn read_proc_net_dev(path: &Path, sys_net: &Path) -> Option<(u64, u64)> {
    let text = fs::read_to_string(path).ok()?;
    let result = parse_proc_net_dev(&text, |iface| {
        let dir = sys_net.join(iface);
        if !dir.join("device").exists() {
            return false;
        }
        fs::read_to_string(dir.join("operstate"))
            .is_ok_and(|s| matches!(s.trim(), "up" | "unknown"))
    });
    Some(result)
}

fn read_root_disk() -> Option<(u64, u64, String)> {
    let file = gio::File::for_path("/");
    let info = file
        .query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE)
        .ok()?;
    let total = info.attribute_uint64("filesystem::size");
    let avail = info.attribute_uint64("filesystem::free");
    if total == 0 {
        return None;
    }
    Some((total, avail.min(total), "/".to_owned()))
}

fn read_battery(power_supply_dir: &Path) -> Option<BatteryState> {
    let entries = fs::read_dir(power_supply_dir).ok()?;
    let mut on_ac = false;
    let mut battery: Option<(u32, String, i32)> = None;

    for entry in entries.flatten() {
        let p = entry.path();
        let kind = fs::read_to_string(p.join("type")).unwrap_or_default();
        match kind.trim() {
            "Mains" | "USB" => {
                if fs::read_to_string(p.join("online")).is_ok_and(|s| s.trim() == "1") {
                    on_ac = true;
                }
            }
            "Battery" if battery.is_none() => {
                let Some(cap) = fs::read_to_string(p.join("capacity"))
                    .ok()
                    .and_then(|s| s.trim().parse::<u32>().ok())
                else {
                    continue;
                };
                let status = fs::read_to_string(p.join("status"))
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                let minutes = estimate_battery_minutes(&p, &status);
                battery = Some((cap.min(100), status, minutes));
            }
            _ => {}
        }
    }

    let (percent, status, minutes) = battery?;
    let charging = status.eq_ignore_ascii_case("Charging");
    let charged = status.eq_ignore_ascii_case("Full");
    let on_power = on_ac || charging || charged;
    Some(BatteryState {
        percent,
        minutes,
        on_power,
        charging,
        charged,
    })
}

fn estimate_battery_minutes(dir: &Path, status: &str) -> i32 {
    let read_u64 = |name: &str| {
        fs::read_to_string(dir.join(name))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
    };
    let (now_opt, full_opt, rate_opt) = match (
        read_u64("energy_now"),
        read_u64("energy_full"),
        read_u64("power_now"),
    ) {
        (Some(n), Some(f), Some(r)) => (Some(n), Some(f), Some(r)),
        _ => (
            read_u64("charge_now"),
            read_u64("charge_full"),
            read_u64("current_now"),
        ),
    };
    let (Some(now), Some(full), Some(rate)) = (now_opt, full_opt, rate_opt) else {
        return -1;
    };
    if rate == 0 {
        return -1;
    }
    let delta = if status.eq_ignore_ascii_case("Charging") {
        full.saturating_sub(now)
    } else if status.eq_ignore_ascii_case("Discharging") {
        now
    } else {
        return -1;
    };
    let mins = (u128::from(delta) * 60) / u128::from(rate);
    i32::try_from(mins).unwrap_or(-1)
}

fn read_cpu_temperature(hwmon_dir: &Path) -> Option<TemperatureReading> {
    let entries = fs::read_dir(hwmon_dir).ok()?;
    let preferred = ["k10temp", "coretemp", "zenpower", "cpu_thermal", "acpitz"];
    let mut best: Option<(usize, TemperatureReading)> = None;

    for entry in entries.flatten() {
        let p = entry.path();
        let name = fs::read_to_string(p.join("name"))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let Some(rank) = preferred.iter().position(|&c| c == name) else {
            continue;
        };
        let Ok(files) = fs::read_dir(&p) else {
            continue;
        };
        let mut max_millic: Option<i64> = None;
        for f in files.flatten() {
            let fname = f.file_name();
            let s = fname.to_string_lossy();
            if s.starts_with("temp")
                && s.ends_with("_input")
                && let Ok(raw) = fs::read_to_string(f.path())
                && let Ok(mc) = raw.trim().parse::<i64>()
                && mc > 0
                && mc < 150_000
            {
                max_millic = Some(max_millic.map_or(mc, |prev| prev.max(mc)));
            }
        }
        if let Some(mc) = max_millic
            && best.as_ref().is_none_or(|(r, _)| rank < *r)
        {
            best = Some((
                rank,
                TemperatureReading {
                    label: name,
                    celsius: mc as f64 / 1000.0,
                },
            ));
        }
    }

    best.map(|(_, t)| t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_meminfo_and_net_dev() {
        let stat = "cpu  100 10 50 800 20 5 15 0 0 0\ncpu0 50 5 25 400 10 2 8 0\n";
        assert_eq!(parse_proc_stat(stat), Some((180, 1000)));

        let mem = "MemTotal:       16000000 kB\nMemFree:         2000000 kB\nMemAvailable:    6000000 kB\n";
        assert_eq!(
            parse_proc_meminfo(mem),
            Some((16_000_000 * 1024, 10_000_000 * 1024))
        );

        let net = concat!(
            "Inter-|   Receive                                                |  Transmit\n",
            " face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n",
            "    lo: 99999 10 0 0 0 0 0 0 88888 10 0 0 0 0 0 0\n",
            "enp1s0: 1000 1 0 0 0 0 0 0 250 1 0 0 0 0 0 0\n",
            "veth01: 5000 1 0 0 0 0 0 0 5000 1 0 0 0 0 0 0\n",
            "wlan0:  2000 1 0 0 0 0 0 0 750 1 0 0 0 0 0 0\n",
        );
        let (rx, tx) = parse_proc_net_dev(net, |iface| iface == "enp1s0" || iface == "wlan0");
        assert_eq!((rx, tx), (3000, 1000));
    }

    #[test]
    fn battery_read_skips_missing_directory_and_parses_present_battery() {
        let dir = std::env::temp_dir().join(format!("flash-bat-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(read_battery(&dir).is_none());

        let bat = dir.join("BAT0");
        fs::create_dir_all(&bat).unwrap();
        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("capacity"), "72\n").unwrap();
        fs::write(bat.join("status"), "Charging\n").unwrap();
        fs::write(bat.join("energy_now"), "30000000\n").unwrap();
        fs::write(bat.join("energy_full"), "50000000\n").unwrap();
        fs::write(bat.join("power_now"), "20000000\n").unwrap();
        let state = read_battery(&dir).unwrap();
        assert_eq!(state.percent, 72);
        assert!(state.charging);
        assert!(state.on_power);
        assert_eq!(state.minutes, 60);
        let _ = fs::remove_dir_all(&dir);
    }
}
