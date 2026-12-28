//! Event-driven PipeWire audio backend via `pactl` (PipeWire-Pulse).
//!
//! Why `pactl` instead of `pipewire-rs`:
//! 1. `pipewire-rs` requires `bindgen` / `libclang` at build time; `libclang` is not installed
//!    on this Arch machine.
//! 2. `apps/linux` sets `#![forbid(unsafe_code)]`; `pactl` needs zero `unsafe` and zero new deps.
//! 3. `pactl subscribe` emits real-time events over stdout (zero polling) for sink, source,
//!    sink-input, and default-device changes.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use flash_core::Core;
use flash_core::plugins::audio::{
    AUDIO_DEVICE_FLAG_DEFAULT_INPUT, AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT, AUDIO_DIRECTION_INPUT,
    AUDIO_DIRECTION_OUTPUT, AudioDeviceRecord, AudioTransport,
};
use gtk4::glib;

/// One PipeWire output sink or input source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub is_output: bool,
    pub is_default: bool,
    pub volume_percent: u32,
    pub muted: bool,
    pub transport: AudioTransport,
}

impl AudioDevice {
    pub fn to_core_record(&self) -> AudioDeviceRecord {
        let mut flags = 0u32;
        if self.is_default {
            flags |= if self.is_output {
                AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT
            } else {
                AUDIO_DEVICE_FLAG_DEFAULT_INPUT
            };
        }
        AudioDeviceRecord {
            uid: self.name.clone(),
            name: self.description.clone(),
            directions: if self.is_output {
                AUDIO_DIRECTION_OUTPUT
            } else {
                AUDIO_DIRECTION_INPUT
            },
            transport: self.transport,
            flags,
        }
    }
}

/// One per-application audio playback stream (`sink-input`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioAppStream {
    pub index: u32,
    pub app_name: String,
    pub media_name: String,
    pub sink_index: u32,
    pub volume_percent: u32,
    pub muted: bool,
}

/// Complete PipeWire audio snapshot for mixer HUD and core device scopes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioSnapshot {
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    pub streams: Vec<AudioAppStream>,
    pub default_sink_muted: bool,
    pub default_source_muted: bool,
}

impl AudioSnapshot {
    pub fn to_core_records(&self) -> Vec<AudioDeviceRecord> {
        let mut out = Vec::with_capacity(self.outputs.len() + self.inputs.len());
        for d in &self.outputs {
            out.push(d.to_core_record());
        }
        for d in &self.inputs {
            out.push(d.to_core_record());
        }
        out
    }
}

/// Reads the full audio snapshot using `pactl -f json`.
pub struct AudioService;

impl AudioService {
    pub fn read_snapshot() -> Result<AudioSnapshot, String> {
        let default_sink = run_pactl(&["get-default-sink"]).unwrap_or_default();
        let default_source = run_pactl(&["get-default-source"]).unwrap_or_default();

        let sinks_json = run_pactl(&["-f", "json", "list", "sinks"])?;
        let sources_json = run_pactl(&["-f", "json", "list", "sources"])?;
        let inputs_json =
            run_pactl(&["-f", "json", "list", "sink-inputs"]).unwrap_or_else(|_| "[]".to_owned());

        let mut outputs = parse_devices_json(&sinks_json, true, default_sink.trim());
        let mut inputs = parse_devices_json(&sources_json, false, default_source.trim());
        let streams = parse_sink_inputs_json(&inputs_json);

        // Pin current default first, then sort alphabetically (`AudioMixerModel.sortedDevices`).
        sort_devices(&mut outputs);
        sort_devices(&mut inputs);

        let default_sink_muted = outputs.iter().any(|d| d.is_default && d.muted);
        let default_source_muted = inputs.iter().any(|d| d.is_default && d.muted);

        Ok(AudioSnapshot {
            outputs,
            inputs,
            streams,
            default_sink_muted,
            default_source_muted,
        })
    }

    pub fn sync_core(core: &Core) -> Result<AudioSnapshot, String> {
        let snap = Self::read_snapshot()?;
        if let Err(err) = core.set_audio_devices(&snap.to_core_records()) {
            crate::panel::report_core_error("set_audio_devices", &err);
        }
        Ok(snap)
    }
}

fn sort_devices(list: &mut [AudioDevice]) {
    list.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| {
                a.description
                    .to_ascii_lowercase()
                    .cmp(&b.description.to_ascii_lowercase())
            })
            .then_with(|| a.index.cmp(&b.index))
    });
}

pub fn set_default_device(is_output: bool, name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Invalid audio device name.".to_owned());
    }
    let sub = if is_output {
        "set-default-sink"
    } else {
        "set-default-source"
    };
    run_pactl(&[sub, name]).map(|_| ())
}

pub fn set_device_volume(is_output: bool, name: &str, percent: u32) -> Result<(), String> {
    let clamped = percent.min(100);
    let sub = if is_output {
        "set-sink-volume"
    } else {
        "set-source-volume"
    };
    run_pactl(&[sub, name, &format!("{clamped}%")]).map(|_| ())
}

pub fn set_device_mute(is_output: bool, name: &str, mute: bool) -> Result<(), String> {
    let sub = if is_output {
        "set-sink-mute"
    } else {
        "set-source-mute"
    };
    run_pactl(&[sub, name, if mute { "1" } else { "0" }]).map(|_| ())
}

pub fn set_stream_volume(index: u32, percent: u32) -> Result<(), String> {
    let clamped = percent.min(100);
    run_pactl(&[
        "set-sink-input-volume",
        &index.to_string(),
        &format!("{clamped}%"),
    ])
    .map(|_| ())
}

pub fn set_stream_mute(index: u32, mute: bool) -> Result<(), String> {
    run_pactl(&[
        "set-sink-input-mute",
        &index.to_string(),
        if mute { "1" } else { "0" },
    ])
    .map(|_| ())
}

pub fn step_default_volume(delta_percent: i32) -> Result<(), String> {
    let arg = if delta_percent >= 0 {
        format!("+{delta_percent}%")
    } else {
        format!("{delta_percent}%")
    };
    run_pactl(&["set-sink-volume", "@DEFAULT_SINK@", &arg]).map(|_| ())
}

pub fn toggle_default_sink_mute() -> Result<(), String> {
    run_pactl(&["set-sink-mute", "@DEFAULT_SINK@", "toggle"]).map(|_| ())
}

/// Toggles default microphone mute and returns the resulting muted state.
pub fn toggle_default_mic_mute() -> Result<bool, String> {
    run_pactl(&["set-source-mute", "@DEFAULT_SOURCE@", "toggle"])?;
    let out = run_pactl(&["get-source-mute", "@DEFAULT_SOURCE@"])?;
    Ok(out.to_ascii_lowercase().contains("yes"))
}

/// Queries PipeWire sink-inputs and returns `(pids, lowercased_names)` for active (uncorked,
/// unmuted) playback streams so Auto-Quit never closes an app playing sound.
pub fn playing_audio_sources() -> (
    std::collections::HashSet<i32>,
    std::collections::HashSet<String>,
) {
    let raw = run_pactl(&["-f", "json", "list", "sink-inputs"]).unwrap_or_else(|_| "[]".to_owned());
    parse_playing_audio_json(&raw)
}

/// Parses `pactl -f json list sink-inputs` into active playback PIDs and lowercased app/binary names.
pub fn parse_playing_audio_json(
    raw: &str,
) -> (
    std::collections::HashSet<i32>,
    std::collections::HashSet<String>,
) {
    let mut pids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (pids, names);
    };
    let Some(list) = val.as_array() else {
        return (pids, names);
    };
    for item in list {
        let corked = item
            .get("corked")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let muted = item
            .get("mute")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        if corked || muted {
            continue;
        }
        let Some(props) = item.get("properties") else {
            continue;
        };
        if let Some(pid_s) = props
            .get("application.process.id")
            .and_then(serde_json::Value::as_str)
            && let Ok(pid) = pid_s.trim().parse::<i32>()
            && pid > 0
        {
            pids.insert(pid);
        }
        for key in [
            "application.name",
            "application.process.binary",
            "node.name",
        ] {
            if let Some(s) = props.get(key).and_then(serde_json::Value::as_str) {
                let lower = s.trim().to_ascii_lowercase();
                if !lower.is_empty() {
                    names.insert(lower);
                }
            }
        }
    }
    (pids, names)
}

fn run_pactl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("pactl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("pactl unavailable: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        let msg = err.trim();
        Err(if msg.is_empty() {
            format!("pactl {} failed", args.first().copied().unwrap_or(""))
        } else {
            msg.to_owned()
        })
    }
}

pub fn parse_devices_json(raw: &str, is_output: bool, default_name: &str) -> Vec<AudioDevice> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list {
        let props = item.get("properties");
        // Skip monitor sources (loopbacks of output sinks).
        if !is_output
            && props
                .and_then(|p| p.get("device.class"))
                .and_then(serde_json::Value::as_str)
                == Some("monitor")
        {
            continue;
        }
        let Some(name) = item.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if !is_output && name.ends_with(".monitor") {
            continue;
        }
        let index = item
            .get("index")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as u32;
        let desc = item
            .get("description")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                props
                    .and_then(|p| p.get("node.nick"))
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or(name)
            .to_owned();
        let muted = item
            .get("mute")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let volume_percent = extract_volume_percent(item.get("volume"));
        let transport = classify_transport(props, name);
        out.push(AudioDevice {
            index,
            name: name.to_owned(),
            description: desc,
            is_output,
            is_default: name == default_name,
            volume_percent,
            muted,
            transport,
        });
    }
    out
}

pub fn parse_sink_inputs_json(raw: &str) -> Vec<AudioAppStream> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(list) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list {
        let Some(index) = item
            .get("index")
            .and_then(serde_json::Value::as_u64)
            .map(|n| n as u32)
        else {
            continue;
        };
        let props = item.get("properties");
        let app_name = props
            .and_then(|p| p.get("application.name"))
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                props
                    .and_then(|p| p.get("node.name"))
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or("Application")
            .to_owned();
        let media_name = props
            .and_then(|p| p.get("media.name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let sink_index = item
            .get("sink")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as u32;
        let muted = item
            .get("mute")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let volume_percent = extract_volume_percent(item.get("volume"));
        out.push(AudioAppStream {
            index,
            app_name,
            media_name,
            sink_index,
            volume_percent,
            muted,
        });
    }
    out
}

fn extract_volume_percent(vol: Option<&serde_json::Value>) -> u32 {
    let Some(obj) = vol.and_then(serde_json::Value::as_object) else {
        return 0;
    };
    let mut sum = 0u64;
    let mut count = 0u64;
    for chan in obj.values() {
        if let Some(pct_s) = chan
            .get("value_percent")
            .and_then(serde_json::Value::as_str)
            && let Some(num) = pct_s
                .trim()
                .strip_suffix('%')
                .and_then(|n| n.parse::<u32>().ok())
        {
            sum += u64::from(num);
            count += 1;
        } else if let Some(raw) = chan.get("value").and_then(serde_json::Value::as_u64) {
            sum += (raw.saturating_mul(100) + 32768) / 65536;
            count += 1;
        }
    }
    (sum + count / 2)
        .checked_div(count)
        .map_or(0, |v| v.min(100) as u32)
}

fn classify_transport(props: Option<&serde_json::Value>, name: &str) -> AudioTransport {
    let bus = props
        .and_then(|p| p.get("device.bus"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let profile = props
        .and_then(|p| p.get("device.profile.name"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let lower_name = name.to_ascii_lowercase();
    if bus.eq_ignore_ascii_case("bluetooth") || lower_name.contains("bluez") {
        AudioTransport::Bluetooth
    } else if profile.contains("hdmi")
        || profile.contains("displayport")
        || lower_name.contains("hdmi")
    {
        AudioTransport::Display
    } else if bus.eq_ignore_ascii_case("usb") || lower_name.contains(".usb-") {
        AudioTransport::Usb
    } else if lower_name.contains("null") || lower_name.contains("virtual") {
        AudioTransport::Virtual
    } else if bus.eq_ignore_ascii_case("pci") || lower_name.contains("analog") {
        AudioTransport::BuiltIn
    } else {
        AudioTransport::Other
    }
}

/// Event-driven watcher running `pactl subscribe` strictly while a consumer needs live updates.
#[derive(Clone)]
pub struct AudioWatcher {
    stop_flag: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl AudioWatcher {
    pub fn stopped() -> Self {
        Self {
            stop_flag: Arc::new(AtomicBool::new(true)),
            child: Arc::new(Mutex::new(None)),
            worker: Arc::new(Mutex::new(None)),
        }
    }

    pub fn is_running(&self) -> bool {
        !self.stop_flag.load(Ordering::Relaxed)
    }

    pub fn start(&self, on_event: impl Fn() + Send + Sync + 'static) {
        if self.is_running() {
            return;
        }
        self.stop_flag.store(false, Ordering::Relaxed);
        let stop = Arc::clone(&self.stop_flag);
        let child_slot = Arc::clone(&self.child);
        let cb = Arc::new(on_event);
        let handle = thread::Builder::new()
            .name("flash-audio-watch".to_owned())
            .spawn(move || {
                let Ok(mut child) = Command::new("pactl")
                    .arg("subscribe")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    stop.store(true, Ordering::Relaxed);
                    return;
                };
                let Some(stdout) = child.stdout.take() else {
                    let _ = child.kill();
                    let _ = child.wait();
                    stop.store(true, Ordering::Relaxed);
                    return;
                };
                if let Ok(mut g) = child_slot.lock() {
                    *g = Some(child);
                }
                let reader = BufReader::new(stdout);
                for line in reader.lines() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(text) = line else {
                        break;
                    };
                    if text.contains("sink") || text.contains("source") || text.contains("server") {
                        let cb_clone = Arc::clone(&cb);
                        glib::MainContext::default().invoke(move || cb_clone());
                    }
                }
                if let Ok(mut g) = child_slot.lock()
                    && let Some(mut c) = g.take()
                {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                stop.store(true, Ordering::Relaxed);
            })
            .ok();
        if let Ok(mut g) = self.worker.lock() {
            *g = handle;
        }
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Ok(mut g) = self.child.lock()
            && let Some(mut c) = g.take()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Ok(mut g) = self.worker.lock()
            && let Some(h) = g.take()
        {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sinks_filters_monitor_sources_and_parses_app_streams() {
        let sinks = r#"[
            {"index":10,"name":"alsa_output.hdmi","description":"Studio HDMI","mute":false,"volume":{"front-left":{"value":32768,"value_percent":"50%"},"front-right":{"value":32768,"value_percent":"50%"}},"properties":{"device.bus":"pci","device.profile.name":"hdmi-stereo"}}
        ]"#;
        let devs = parse_devices_json(sinks, true, "alsa_output.hdmi");
        assert_eq!(devs.len(), 1);
        assert!(devs[0].is_default);
        assert_eq!(devs[0].volume_percent, 50);
        assert_eq!(devs[0].transport, AudioTransport::Display);

        let sources = r#"[
            {"index":1,"name":"alsa_output.hdmi.monitor","description":"Monitor","mute":false,"volume":{},"properties":{"device.class":"monitor"}},
            {"index":2,"name":"alsa_input.usb-mic","description":"USB Mic","mute":true,"volume":{"mono":{"value":52428,"value_percent":"80%"}},"properties":{"device.bus":"usb"}}
        ]"#;
        let ins = parse_devices_json(sources, false, "alsa_input.usb-mic");
        assert_eq!(ins.len(), 1);
        assert_eq!(ins[0].description, "USB Mic");
        assert!(ins[0].muted);
        assert_eq!(ins[0].transport, AudioTransport::Usb);

        let inputs = r#"[
            {"index":42,"sink":10,"mute":false,"volume":{"front-left":{"value_percent":"75%"}},"properties":{"application.name":"Firefox","media.name":"Stream"}}
        ]"#;
        let streams = parse_sink_inputs_json(inputs);
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].app_name, "Firefox");
        assert_eq!(streams[0].volume_percent, 75);
    }
}
