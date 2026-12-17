//! The chips' cheap readings, taken on the UI thread from the bar's own timer and only for the
//! chips that show: local time, battery, CPU and memory load, GPU load (performance counters),
//! network kind and throughput, and the master volume (Core Audio). Nothing here is logged.

use std::time::Instant;

use windows::Win32::Foundation::{FILETIME, NO_ERROR};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCWSTR, w};

use super::telemetry::{self, Meter, Rates, Times};

/// The local date and time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Clock {
    /// 0 = Sunday.
    pub weekday: u16,
    /// Day of the month.
    pub day: u16,
    /// 1 = January.
    pub month: u16,
    /// 0..23.
    pub hour: u16,
    /// 0..59.
    pub minute: u16,
    /// The year.
    pub year: u16,
}

/// The battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// 0..100.
    pub percent: u8,
    /// Whether it charges (or the plug is in).
    pub charging: bool,
    /// Minutes left on battery, when Windows knows.
    pub minutes_left: Option<u32>,
}

/// The network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Connected over Wi-Fi.
    Wifi,
    /// Connected by cable.
    Ethernet,
    /// No connected hardware adapter.
    Offline,
}

/// The volume.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    /// 0..1.
    pub level: f32,
    /// Muted.
    pub muted: bool,
}

/// The local time now.
#[must_use]
pub fn clock() -> Clock {
    // SAFETY: a plain read of the local time.
    let t = unsafe { GetLocalTime() };
    Clock {
        weekday: t.wDayOfWeek,
        day: t.wDay,
        month: t.wMonth,
        hour: t.wHour,
        minute: t.wMinute,
        year: t.wYear,
    }
}

/// The battery, or `None` on a machine without one.
#[must_use]
pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: `s` outlives the call.
    unsafe { GetSystemPowerStatus(&raw mut s) }.ok()?;
    // 128: no system battery; 255: unknown.
    if s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: s.BatteryLifePercent,
        charging: s.BatteryFlag & 8 != 0 || s.ACLineStatus == 1,
        minutes_left: (s.BatteryLifeTime != u32::MAX && s.ACLineStatus != 1)
            .then_some(s.BatteryLifeTime / 60),
    })
}

/// Memory in use, 0..1.
#[must_use]
pub fn memory() -> Option<f32> {
    memory_detail().map(|m| m.0)
}

/// Memory in use as a fraction, with the bytes in use and installed.
#[must_use]
pub fn memory_detail() -> Option<(f32, u64, u64)> {
    let mut m = MEMORYSTATUSEX {
        dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).unwrap_or(64),
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `m` is sized and outlives the call.
    unsafe { GlobalMemoryStatusEx(&raw mut m) }.ok()?;
    Some((
        crate::units::fu(m.dwMemoryLoad.min(100)) / 100.0,
        m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        m.ullTotalPhys,
    ))
}

/// Seconds since the system started.
#[must_use]
pub fn uptime_s() -> u64 {
    // SAFETY: a plain read of the tick count.
    let ms = unsafe { GetTickCount64() };
    ms / 1000
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// Samples CPU, GPU and network between calls.
pub struct Sampler {
    cpu: Option<Times>,
    gpu: Option<Gpu>,
    gpu_failed: bool,
    net: Meter,
    net_at: Option<Instant>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    /// A sampler with no history yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            cpu: None,
            gpu: None,
            gpu_failed: false,
            net: Meter::default(),
            net_at: None,
        }
    }

    /// The CPU load since the last call, 0..1 (the first call has nothing to compare: `None`).
    pub fn cpu(&mut self) -> Option<f32> {
        let (mut idle, mut kernel, mut user) = Default::default();
        // SAFETY: the out values outlive the call.
        unsafe {
            GetSystemTimes(
                Some(&raw mut idle),
                Some(&raw mut kernel),
                Some(&raw mut user),
            )
        }
        .ok()?;
        let now = Times {
            idle: ticks(idle),
            kernel: ticks(kernel),
            user: ticks(user),
        };
        let before = self.cpu.replace(now)?;
        telemetry::cpu_load(before, now)
    }

    /// The busiest 3D engine load summed per GPU, 0..1, or `None` where counters are missing.
    pub fn gpu(&mut self) -> Option<f32> {
        if self.gpu_failed {
            return None;
        }
        if self.gpu.is_none() {
            self.gpu = Gpu::open();
            if self.gpu.is_none() {
                self.gpu_failed = true;
                return None;
            }
        }
        self.gpu.as_ref().and_then(Gpu::read)
    }

    /// The network kind and throughput since the last call.
    pub fn network(&mut self) -> (Link, Rates) {
        let (link, rx, tx) = interfaces();
        let now = Instant::now();
        let millis = self.net_at.replace(now).map_or(0, |t| {
            u64::try_from(now.duration_since(t).as_millis()).unwrap_or(0)
        });
        (link, self.net.feed(rx, tx, millis))
    }

    /// Forgets the GPU query (the chip went away).
    pub fn drop_gpu(&mut self) {
        self.gpu = None;
        self.gpu_failed = false;
    }
}

/// Up hardware adapters: the link kind and their byte counters summed.
fn interfaces() -> (Link, u64, u64) {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: the table is allocated by the call and freed below exactly once.
    unsafe {
        if GetIfTable2(&raw mut table) != NO_ERROR || table.is_null() {
            return (Link::Offline, 0, 0);
        }
        let count = (*table).NumEntries as usize;
        let rows = std::ptr::addr_of!((*table).Table)
            .cast::<windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>();
        let (mut link, mut rx, mut tx) = (Link::Offline, 0u64, 0u64);
        for i in 0..count {
            let row = &*rows.add(i);
            // Bit 0 of the flags: a hardware interface (not a filter or virtual adapter).
            let hardware = row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            if !hardware || row.OperStatus != IfOperStatusUp {
                continue;
            }
            rx = rx.saturating_add(row.InOctets);
            tx = tx.saturating_add(row.OutOctets);
            link = match (link, row.Type) {
                (Link::Ethernet, _) | (_, 6) => Link::Ethernet,
                (_, 71) => Link::Wifi,
                (l, _) => l,
            };
        }
        FreeMibTable(table.cast());
        (link, rx, tx)
    }
}

/// The GPU engine counters.
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Gpu {
    fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: a query and one wildcard counter of our own; closed in Drop.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"),
                0,
                &raw mut counter,
            ) != 0
            {
                let _ = PdhCloseQuery(query);
                return None;
            }
            // Rate counters need a first sample to compare with.
            let _ = PdhCollectQueryData(query);
        }
        Some(Self { query, counter })
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "a load shown as a whole percentage"
    )]
    fn read(&self) -> Option<f32> {
        // SAFETY: two-call buffer pattern on our own counter; the buffer outlives both calls and is
        // aligned for the items it holds.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut bytes, mut count) = (0u32, 0u32);
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &raw mut bytes,
                &raw mut count,
                None,
            );
            if status != PDH_MORE_DATA || bytes == 0 {
                return None;
            }
            let item = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> =
                Vec::with_capacity((bytes as usize).div_ceil(item));
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &raw mut bytes,
                &raw mut count,
                Some(buffer.as_mut_ptr()),
            ) != 0
            {
                return None;
            }
            buffer.set_len((count as usize).min(buffer.capacity()));
            let mut total = 0.0_f64;
            for it in &buffer {
                // 0 and 1 are PDH_CSTATUS_VALID_DATA and PDH_CSTATUS_NEW_DATA.
                if it.FmtValue.CStatus <= 1 {
                    total += it.FmtValue.Anonymous.doubleValue;
                }
            }
            Some((total / 100.0).clamp(0.0, 1.0) as f32)
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: closing our own query once.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}

/// The default output's master volume.
pub struct Audio {
    endpoint: Option<IAudioEndpointVolume>,
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

impl Audio {
    /// Nothing opened yet (the first read opens the default output).
    #[must_use]
    pub fn new() -> Self {
        Self { endpoint: None }
    }

    fn open() -> Option<IAudioEndpointVolume> {
        // SAFETY: COM is initialized on the UI thread; the objects are reference counted.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            device
                .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                .ok()
        }
    }

    /// The volume now; reopens the default output once when the old one is gone.
    pub fn read(&mut self) -> Option<Volume> {
        for _ in 0..2 {
            if self.endpoint.is_none() {
                self.endpoint = Self::open();
            }
            let e = self.endpoint.as_ref()?;
            // SAFETY: plain reads on a live endpoint.
            let read = unsafe {
                e.GetMasterVolumeLevelScalar()
                    .and_then(|level| e.GetMute().map(|m| (level, m.as_bool())))
            };
            match read {
                Ok((level, muted)) => return Some(Volume { level, muted }),
                Err(_) => self.endpoint = None,
            }
        }
        None
    }

    /// Sets the volume (0..1); a change also unmutes, like the volume keys. Lazily opens the
    /// default output (and retries once if the device changed) so writes work even when periodic
    /// reads run on the background worker thread.
    pub fn set(&mut self, level: f32) -> Option<Volume> {
        let level = level.clamp(0.0, 1.0);
        for _ in 0..2 {
            if self.endpoint.is_none() {
                self.endpoint = Self::open();
            }
            let e = self.endpoint.as_ref()?;
            // SAFETY: plain writes on a live endpoint; no event context.
            let res = unsafe {
                e.SetMasterVolumeLevelScalar(level, std::ptr::null())
                    .and_then(|()| e.SetMute(false, std::ptr::null()))
            };
            match res {
                Ok(()) => return self.read(),
                Err(_) => self.endpoint = None,
            }
        }
        None
    }

    /// Mutes or unmutes. Lazily opens the default output (and retries once if the device changed)
    /// so writes work even when periodic reads run on the background worker thread.
    pub fn set_muted(&mut self, muted: bool) -> Option<Volume> {
        for _ in 0..2 {
            if self.endpoint.is_none() {
                self.endpoint = Self::open();
            }
            let e = self.endpoint.as_ref()?;
            // SAFETY: a plain write on a live endpoint; no event context.
            let res = unsafe { e.SetMute(muted, std::ptr::null()) };
            match res {
                Ok(()) => return self.read(),
                Err(_) => self.endpoint = None,
            }
        }
        None
    }
}
