//! PipeWire 16 kHz mono s16le capture (`pw-record` / `pw-cat`), RMS level meter, WAV framing,
//! silence gate, and idempotent default-sink audio ducking via `pactl`.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crate::audio::backend::AudioService;
use crate::tools::helpers::find_program;

use super::DictationDuckMode;

/// `DictationMetrics.swift`: `whisperSampleRate = 16_000`.
pub const SAMPLE_RATE: u32 = 16_000;
/// Single mono channel for whisper.cpp.
pub const CHANNELS: u16 = 1;
/// `DictationMetrics.swift`: `hybridMaxPCMBytes = 16_000 * 2 * 60 * 5` (5 min = 9.6 MB).
pub const MAX_PCM_BYTES: usize = 16_000 * 2 * 60 * 5;
/// Minimum captured length (0.15 s) before sending audio to whisper.cpp.
pub const MIN_PCM_BYTES: usize = (SAMPLE_RATE as usize) * 2 * 15 / 100;
/// `DictationMetrics.swift`: `rmsFullScale = 0.3`.
pub const RMS_FULL_SCALE: f32 = 0.3;
/// `DictationMetrics.swift`: `levelSmoothing = 0.45`.
pub const LEVEL_SMOOTHING: f64 = 0.45;
/// `DictationMetrics.swift`: `duckFactor = 0.2` (20%).
pub const DUCK_FACTOR: f32 = 0.2;
/// Peak RMS below this floor means digital silence / muted mic, avoiding empty whisper calls.
pub const SILENCE_RMS_FLOOR: f32 = 0.002;
/// Read chunk size: 1024 frames of s16le mono (~64 ms, matches `DictationMetrics.tapBufferFrames`).
const READ_CHUNK_BYTES: usize = 1024 * 2;

/// One selectable microphone source from PipeWire/Pulse (`pactl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDevice {
    pub name: String,
    pub description: String,
    pub is_default: bool,
}

/// Returns non-monitor PipeWire input sources for the microphone picker.
pub fn list_input_sources() -> Vec<InputDevice> {
    let Ok(snap) = AudioService::read_snapshot() else {
        return Vec::new();
    };
    snap.inputs
        .into_iter()
        .map(|d| InputDevice {
            name: d.name,
            description: d.description,
            is_default: d.is_default,
        })
        .collect()
}

/// Locates `pw-record` (preferred) or `pw-cat` on `PATH`.
pub fn find_recorder_program() -> Option<(std::path::PathBuf, bool)> {
    if let Some(p) = find_program("pw-record") {
        return Some((p, false));
    }
    find_program("pw-cat").map(|p| (p, true))
}

/// Formats `pw-record` / `pw-cat --record` arguments for 16 kHz mono s16le raw PCM on stdout.
pub fn recorder_args(use_pw_cat: bool, target_node: Option<&str>) -> Vec<String> {
    let mut args = Vec::with_capacity(14);
    if use_pw_cat {
        args.push("--record".to_owned());
    }
    args.extend([
        "--raw".to_owned(),
        "--rate".to_owned(),
        SAMPLE_RATE.to_string(),
        "--channels".to_owned(),
        CHANNELS.to_string(),
        "--format".to_owned(),
        "s16".to_owned(),
        "--media-category".to_owned(),
        "Capture".to_owned(),
        "--media-role".to_owned(),
        "Speech".to_owned(),
    ]);
    if let Some(node) = target_node.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--target".to_owned());
        args.push(node.to_owned());
    }
    args.push("-".to_owned());
    args
}

/// Encodes 16-bit little-endian mono PCM into a standard RIFF WAVE file (mirrors `WAVFile.data`).
pub fn wav_bytes(pcm16_le: &[u8], sample_rate: u32, channels: u16) -> Vec<u8> {
    let bytes_per_sample: u16 = 2;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bytes_per_sample);
    let block_align = channels * bytes_per_sample;
    let data_len = pcm16_le.len() as u32;
    let riff_size = 36u32.saturating_add(data_len);

    let mut out = Vec::with_capacity(44 + pcm16_le.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format tag
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&(bytes_per_sample * 8).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm16_le);
    out
}

/// Computes normalized RMS (`0.0..=1.0`) for little-endian signed 16-bit PCM bytes.
pub fn pcm16_rms(chunk: &[u8]) -> f32 {
    let samples = chunk.len() / 2;
    if samples == 0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for pair in chunk.as_chunks::<2>().0 {
        let s = i16::from_le_bytes([pair[0], pair[1]]) as f64 / 32768.0;
        sum += s * s;
    }
    (sum / samples as f64).sqrt() as f32
}

/// Maps RMS to the pill's `0..=1` bar level (`DictationLevel.normalized`).
pub fn normalized_level(rms: f32) -> f64 {
    let share = (rms.max(0.0) / RMS_FULL_SCALE) as f64;
    share.sqrt().min(1.0)
}

/// Returns `true` when captured audio is too short or effectively silent.
pub fn is_silent_or_empty(pcm: &[u8], peak_rms: f32) -> bool {
    pcm.len() < MIN_PCM_BYTES || peak_rms < SILENCE_RMS_FLOOR
}

/// Captured audio snapshot returned when recording finishes.
pub struct RecordedAudio {
    pub pcm: Vec<u8>,
    pub peak_rms: f32,
    pub hit_limit: bool,
}

impl RecordedAudio {
    pub fn is_silent(&self) -> bool {
        is_silent_or_empty(&self.pcm, self.peak_rms)
    }
}

/// Active `pw-record` capture session bounded by [`MAX_PCM_BYTES`].
pub struct AudioCapture {
    stop_flag: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    pcm: Arc<Mutex<Vec<u8>>>,
    peak_rms: Arc<Mutex<f32>>,
    hit_limit: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AudioCapture {
    pub fn start(
        target_node: Option<&str>,
        on_level: impl Fn(f64) + Send + 'static,
        on_limit: impl FnOnce() + Send + 'static,
        on_exit_error: impl FnOnce(String) + Send + 'static,
    ) -> Result<Self, String> {
        let Some((bin, use_pw_cat)) = find_recorder_program() else {
            return Err(
                "Dictation requires PipeWire (pw-record), which is not installed.".to_owned(),
            );
        };
        let args = recorder_args(use_pw_cat, target_node);
        let mut child = Command::new(bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not start the microphone recorder.".to_owned())?;
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Microphone audio stream is unavailable.".to_owned());
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let pcm = Arc::new(Mutex::new(Vec::new()));
        let peak_rms = Arc::new(Mutex::new(0.0f32));
        let hit_limit = Arc::new(AtomicBool::new(false));

        let stop_bg = Arc::clone(&stop_flag);
        let child_bg = Arc::clone(&child_slot);
        let pcm_bg = Arc::clone(&pcm);
        let peak_bg = Arc::clone(&peak_rms);
        let limit_bg = Arc::clone(&hit_limit);

        let worker = thread::Builder::new()
            .name("flash-dictation-mic".to_owned())
            .spawn(move || {
                let mut buf = [0u8; READ_CHUNK_BYTES];
                let mut carry: Option<u8> = None;
                let mut read_err = false;
                while !stop_bg.load(Ordering::Acquire) {
                    match stdout.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let aligned = frame_aligned_slice(&buf[..n], &mut carry);
                            if aligned.is_empty() {
                                continue;
                            }
                            let rms = pcm16_rms(&aligned);
                            if let Ok(mut p) = peak_bg.lock()
                                && rms > *p
                            {
                                *p = rms;
                            }
                            on_level(normalized_level(rms));

                            let reached_cap = if let Ok(mut data) = pcm_bg.lock() {
                                let remaining = MAX_PCM_BYTES.saturating_sub(data.len());
                                let take = aligned.len().min(remaining);
                                data.extend_from_slice(&aligned[..take]);
                                data.len() >= MAX_PCM_BYTES
                            } else {
                                true
                            };
                            if reached_cap {
                                limit_bg.store(true, Ordering::Release);
                                stop_bg.store(true, Ordering::Release);
                                terminate_child(&child_bg);
                                on_limit();
                                return;
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => {
                            read_err = true;
                            break;
                        }
                    }
                }
                let status = wait_or_kill(&child_bg);
                if !stop_bg.load(Ordering::Acquire)
                    && (read_err || !status.is_some_and(|s| s.success()))
                {
                    on_exit_error("The microphone stopped unexpectedly.".to_owned());
                }
            })
            .map_err(|_| "Could not start the microphone worker.".to_owned())?;

        Ok(Self {
            stop_flag,
            child: child_slot,
            pcm,
            peak_rms,
            hit_limit,
            worker: Some(worker),
        })
    }

    /// Stops recording immediately, reaps `pw-record`, and returns captured PCM.
    pub fn stop(mut self) -> RecordedAudio {
        self.stop_flag.store(true, Ordering::Release);
        terminate_child(&self.child);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        let pcm = self
            .pcm
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default();
        let peak_rms = self.peak_rms.lock().map(|v| *v).unwrap_or(0.0);
        let hit_limit = self.hit_limit.load(Ordering::Acquire);
        RecordedAudio {
            pcm,
            peak_rms,
            hit_limit,
        }
    }

    /// Stops recording and discards captured PCM.
    pub fn cancel(self) {
        let _ = self.stop();
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        terminate_child(&self.child);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

/// Ensures every emitted byte slice contains complete 16-bit samples even if `read()` splits a sample.
fn frame_aligned_slice(incoming: &[u8], carry: &mut Option<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(incoming.len() + 1);
    if let Some(prev) = carry.take() {
        out.push(prev);
    }
    out.extend_from_slice(incoming);
    if out.len() % 2 == 1 {
        *carry = out.pop();
    }
    out
}

fn terminate_child(slot: &Arc<Mutex<Option<Child>>>) {
    if let Ok(mut guard) = slot.lock()
        && let Some(ref mut c) = *guard
    {
        let _ = c.kill();
    }
}

fn wait_or_kill(slot: &Arc<Mutex<Option<Child>>>) -> Option<std::process::ExitStatus> {
    let mut child = slot.lock().ok()?.take()?;
    child.wait().ok()
}

/// Lowers or mutes default output volume while listening and restores it idempotently.
#[derive(Default)]
pub struct AudioDucker {
    state: Arc<Mutex<Option<DuckChange>>>,
}

#[derive(Debug, Clone)]
enum DuckChange {
    Ducked { sink: String, prev_percent: u32 },
    Muted { sink: String },
}

impl AudioDucker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&self, mode: DictationDuckMode) {
        if mode == DictationDuckMode::Off {
            return;
        }
        let Ok(guard) = self.state.lock() else {
            return;
        };
        if guard.is_some() {
            return;
        }
        drop(guard);

        let Ok(snap) = AudioService::read_snapshot() else {
            return;
        };
        let Some(default_sink) = snap.outputs.into_iter().find(|d| d.is_default) else {
            return;
        };
        if default_sink.muted {
            return;
        }
        match mode {
            DictationDuckMode::Off => {}
            DictationDuckMode::Duck => {
                let target = ((default_sink.volume_percent as f32) * DUCK_FACTOR)
                    .round()
                    .clamp(0.0, 100.0) as u32;
                if default_sink.volume_percent > target
                    && crate::audio::backend::set_device_volume(true, &default_sink.name, target)
                        .is_ok()
                    && let Ok(mut guard) = self.state.lock()
                {
                    *guard = Some(DuckChange::Ducked {
                        sink: default_sink.name,
                        prev_percent: default_sink.volume_percent,
                    });
                }
            }
            DictationDuckMode::Mute => {
                if crate::audio::backend::set_device_mute(true, &default_sink.name, true).is_ok()
                    && let Ok(mut guard) = self.state.lock()
                {
                    *guard = Some(DuckChange::Muted {
                        sink: default_sink.name,
                    });
                }
            }
        }
    }

    pub fn restore(&self) {
        let change = self.state.lock().ok().and_then(|mut g| g.take());
        let Some(change) = change else {
            return;
        };
        match change {
            DuckChange::Ducked { sink, prev_percent } => {
                let _ = crate::audio::backend::set_device_volume(true, &sink, prev_percent);
            }
            DuckChange::Muted { sink } => {
                let _ = crate::audio::backend::set_device_mute(true, &sink, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_16khz_mono_wav_header() {
        let pcm = [0u8; 320];
        let wav = wav_bytes(&pcm, 16_000, 1);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]),
            36 + 320
        );
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1); // mono
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            16_000
        );
        assert_eq!(
            u32::from_le_bytes([wav[28], wav[29], wav[30], wav[31]]),
            32_000
        );
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(
            u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]),
            320
        );
        assert_eq!(wav.len(), 44 + 320);
    }

    #[test]
    fn aligns_split_samples_across_reads() {
        let mut carry = None;
        let first = frame_aligned_slice(&[0x01, 0x02, 0x03], &mut carry);
        assert_eq!(first, vec![0x01, 0x02]);
        assert_eq!(carry, Some(0x03));
        let second = frame_aligned_slice(&[0x04, 0x05, 0x06], &mut carry);
        assert_eq!(second, vec![0x03, 0x04, 0x05, 0x06]);
        assert_eq!(carry, None);
    }

    #[test]
    fn computes_rms_level_and_silence_gate() {
        let silence = [0u8; MIN_PCM_BYTES];
        assert!(is_silent_or_empty(&silence, pcm16_rms(&silence)));
        assert_eq!(normalized_level(0.0), 0.0);

        let loud: Vec<u8> = (0..1600).flat_map(|_| (16384i16).to_le_bytes()).collect();
        let rms = pcm16_rms(&loud);
        assert!(rms > 0.45);
        assert_eq!(normalized_level(rms), 1.0);
        assert!(!is_silent_or_empty(&[0u8; MIN_PCM_BYTES], rms));
    }

    #[test]
    fn builds_pw_record_and_pw_cat_args() {
        let args = recorder_args(false, Some("alsa_input.usb-mic"));
        assert!(args.contains(&"--raw".to_owned()));
        assert!(args.contains(&"16000".to_owned()));
        assert!(args.contains(&"--target".to_owned()));
        assert!(args.contains(&"alsa_input.usb-mic".to_owned()));
        assert_eq!(args.last().map(String::as_str), Some("-"));

        let cat_args = recorder_args(true, None);
        assert_eq!(cat_args.first().map(String::as_str), Some("--record"));
        assert!(!cat_args.contains(&"--target".to_owned()));
    }
}
