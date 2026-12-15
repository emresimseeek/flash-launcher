//! The chips' slow work on its own thread, so the UI thread never waits on it: monitor brightness
//! over DDC/CI (each call takes tens of milliseconds), the unread notification count (only when
//! the user allowed notification access; otherwise the chip stays hidden) and the playing track's
//! timeline from the system media session, for the island's progress bar. Also the opt-in chips'
//! reads: the privacy dots, the wireless device levels and the Wi-Fi and Bluetooth radios. The top
//! bar's periodic battery, volume and network reads run here too, so a slow driver or a COM call that
//! blocks never stalls the bar's frame.

use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::NotificationKinds;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use crate::chips::sources::{self, Audio, Battery, Link, Sampler, Volume};
use crate::chips::telemetry::Rates;
use crate::privacy::{self, Privacy};
use crate::radios::{self, Access, Radios};
use crate::ui::{Courier, Delivery};
use crate::wireless_battery::{self, Device};

/// A job for the worker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Job {
    /// Read the brightness of the monitor with this handle.
    ReadBrightness(isize),
    /// Set the brightness (0..1) of the monitor with this handle.
    SetBrightness(isize, f32),
    /// Count the unread notifications.
    Notifications,
    /// Read the playing track's timeline.
    Timeline,
    /// Check whether the microphone or the camera is in use.
    Privacy,
    /// Read the wireless device levels.
    Wireless,
    /// Read the Wi-Fi and Bluetooth radios.
    Radios,
    /// Switch a radio on or off, then read both again.
    SetRadio(radios::Kind, bool),
    /// Read the top bar's sensors that are shown.
    Sensors(SensorAsk),
}

/// Which of the top bar's sensors one tick reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SensorAsk {
    /// The battery chip is shown.
    pub battery: bool,
    /// The audio chip is shown.
    pub audio: bool,
    /// The network or telemetry chip is shown and this tick samples throughput.
    pub network: bool,
}

/// The top bar's sensor readings; a sensor not asked for is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SensorReadings {
    /// The battery (`Some(None)`: asked, but there is no battery).
    pub battery: Option<Option<Battery>>,
    /// The master volume (`Some(None)`: asked, but no output answers).
    pub volume: Option<Option<Volume>>,
    /// The link kind and the throughput since the last network read.
    pub network: Option<(Link, Rates)>,
}

/// Where the playing track is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    /// The position now, in milliseconds.
    pub position_ms: u64,
    /// The track's length, in milliseconds.
    pub length_ms: u64,
    /// Whether it plays (so the position moves on).
    pub playing: bool,
}

/// What a job found.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The brightness, 0..1 (`None`: the monitor does not answer DDC/CI).
    Brightness(Option<f32>),
    /// The unread count (`None`: access not allowed).
    Notifications(Option<u32>),
    /// The timeline (`None`: no session or no length).
    Timeline(Option<Timeline>),
    /// What is in use.
    Privacy(Privacy),
    /// The devices that report a level, lowest first.
    Wireless(Vec<Device>),
    /// The radios.
    Radios(Radios),
    /// The top bar's sensors.
    Sensors(SensorReadings),
}

/// What the worker thread keeps between jobs; made on that thread, so its COM objects live there.
#[derive(Default)]
struct Held {
    access: Access,
    audio: Audio,
    sampler: Sampler,
}

/// The worker thread.
pub struct Worker {
    tx: Sender<Job>,
}

impl Worker {
    /// Starts the worker; answers come back through `courier`.
    #[must_use]
    pub fn spawn(courier: Courier) -> Option<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("flash-shell-chips".to_owned())
            .spawn(move || {
                // SAFETY: once at the start of this thread; WinRT here wants the MTA.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let mut held = Held::default();
                while let Ok(first) = rx.recv() {
                    // Settle bursts (a wheel spin queues many sets): only the newest of each kind runs.
                    let mut jobs = vec![first];
                    jobs.extend(rx.try_iter());
                    for job in newest(jobs) {
                        let answer = run(job, &mut held);
                        courier.deliver(Delivery::Chips(answer));
                    }
                }
            })
            .ok()?;
        Some(Self { tx })
    }

    /// Queues `job`.
    pub fn ask(&self, job: Job) {
        let _ = self.tx.send(job);
    }
}

fn newest(jobs: Vec<Job>) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    for job in jobs.into_iter().rev() {
        let same = out
            .iter()
            .any(|o| std::mem::discriminant(o) == std::mem::discriminant(&job));
        if !same {
            out.push(job);
        }
    }
    out.reverse();
    out
}

fn run(job: Job, held: &mut Held) -> Answer {
    let access = &mut held.access;
    match job {
        Job::ReadBrightness(monitor) => Answer::Brightness(brightness(monitor, None)),
        Job::SetBrightness(monitor, value) => Answer::Brightness(brightness(monitor, Some(value))),
        Job::Notifications => Answer::Notifications(notifications()),
        Job::Timeline => Answer::Timeline(timeline()),
        Job::Privacy => Answer::Privacy(privacy::read()),
        Job::Wireless => Answer::Wireless(wireless_battery::read()),
        Job::Radios => Answer::Radios(radios::read(access)),
        Job::SetRadio(kind, on) => Answer::Radios(radios::set(access, kind, on)),
        Job::Sensors(ask) => Answer::Sensors(sensors(ask, &mut held.audio, &mut held.sampler)),
    }
}

/// Reads the sensors `ask` names.
fn sensors(ask: SensorAsk, audio: &mut Audio, sampler: &mut Sampler) -> SensorReadings {
    SensorReadings {
        battery: ask.battery.then(sources::battery),
        volume: ask.audio.then(|| audio.read()),
        network: ask.network.then(|| sampler.network()),
    }
}

/// Reads (and with `set`, first writes) the brightness of the first physical monitor behind
/// `monitor` that answers.
fn brightness(monitor: isize, set: Option<f32>) -> Option<f32> {
    let handle = HMONITOR(monitor as *mut _);
    let mut count = 0u32;
    // SAFETY: a count query for a monitor handle (stale handles fail).
    unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(handle, &raw mut count) }.ok()?;
    if count == 0 {
        return None;
    }
    let mut list = vec![PHYSICAL_MONITOR::default(); count.min(8) as usize];
    // SAFETY: the array is sized for the count asked for; it is released below.
    unsafe { GetPhysicalMonitorsFromHMONITOR(handle, &mut list) }.ok()?;
    let mut found = None;
    for m in &list {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        // SAFETY: plain DDC/CI calls on a physical monitor handle we own until the release.
        unsafe {
            if GetMonitorBrightness(m.hPhysicalMonitor, &raw mut min, &raw mut cur, &raw mut max)
                == 0
                || max <= min
            {
                continue;
            }
            if let Some(v) = set {
                let span = crate::units::fu(max - min);
                let target = min + crate::units::size(v.clamp(0.0, 1.0) * span).min(max - min);
                let target = if v <= 0.0 { min } else { target };
                if SetMonitorBrightness(m.hPhysicalMonitor, target) != 0 {
                    cur = target;
                }
            }
        }
        found = Some(crate::units::fu(cur - min.min(cur)) / crate::units::fu(max - min));
        break;
    }
    // SAFETY: releasing exactly the array GetPhysicalMonitorsFromHMONITOR filled.
    let _ = unsafe { DestroyPhysicalMonitors(&list) };
    found
}

fn notifications() -> Option<u32> {
    let listener = UserNotificationListener::Current().ok()?;
    if listener.GetAccessStatus().ok()? != UserNotificationListenerAccessStatus::Allowed {
        return None;
    }
    let list = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .ok()?
        .join()
        .ok()?;
    list.Size().ok()
}

/// 100 ns ticks between 1601-01-01 and 1970-01-01.
const EPOCH_GAP: i64 = 116_444_736_000_000_000;

fn timeline() -> Option<Timeline> {
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .join()
        .ok()?;
    let session = manager.GetCurrentSession().ok()?;
    let t = session.GetTimelineProperties().ok()?;
    let playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok())
        == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    let length = t.EndTime().ok()?.Duration - t.StartTime().ok()?.Duration;
    if length <= 0 {
        return None;
    }
    let mut position = t.Position().ok()?.Duration;
    // The position is current as of LastUpdatedTime; a playing track has moved on since.
    if playing && let Ok(updated) = t.LastUpdatedTime() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_micros()).ok())
            .map_or(0, |us| us * 10 + EPOCH_GAP);
        if updated.UniversalTime > 0 && now > updated.UniversalTime {
            position += now - updated.UniversalTime;
        }
    }
    let ms = |ticks: i64| u64::try_from(ticks.max(0) / 10_000).unwrap_or(0);
    Some(Timeline {
        position_ms: ms(position.min(length)),
        length_ms: ms(length),
        playing,
    })
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
