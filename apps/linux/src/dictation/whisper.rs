//! Local whisper.cpp inference: warm loopback `whisper-server` (ephemeral `127.0.0.1` port,
//! 300 s idle shutdown) with `whisper-cli` fallback. Audio, prompts, transcripts, and paths
//! are never logged, and temporary WAV/TXT files are unconditionally deleted after inference.

use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::WhisperModelSize;
use super::audio::{SAMPLE_RATE, wav_bytes};
use super::models::WhisperModelManager;

/// `WhisperServerManager.swift`: `loopbackHost = "127.0.0.1"`.
pub const LOOPBACK_HOST: &str = "127.0.0.1";
/// `WhisperServerManager.swift`: `idleTimeout = .seconds(300)`.
pub const SERVER_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// `DictationMetrics.swift`: `whisperServerStartupTimeout = .seconds(25)`.
pub const SERVER_STARTUP_TIMEOUT: Duration = Duration::from_secs(25);
/// `WhisperServerManager.swift`: `transcribe` default timeout (60 s).
pub const SERVER_INFERENCE_TIMEOUT: Duration = Duration::from_secs(60);
/// `DictationMetrics.swift`: `whisperTimeout = .seconds(120)`.
pub const CLI_TIMEOUT: Duration = Duration::from_secs(120);
/// `DictationMetrics.swift`: `promptTermLimit = 40`.
pub const PROMPT_TERM_LIMIT: usize = 40;
/// `DictationMetrics.swift`: dynamic audio context constants.
const AUDIO_FRAMES_PER_SECOND: f64 = 50.0;
const FULL_AUDIO_CONTEXT_FRAMES: i32 = 1500;
const REDUCED_AUDIO_CONTEXT_MAX_DURATION: f64 = 25.0;
const AUDIO_CONTEXT_SAFETY_MARGIN: f64 = 1.5;
const AUDIO_CONTEXT_FRAME_ROUNDING: f64 = 64.0;
const AUDIO_CONTEXT_MINIMUM_FRAMES: i32 = 128;

const HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(25);
const HEALTH_REQUEST_TIMEOUT: Duration = Duration::from_millis(500);
const CLI_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;
const MULTIPART_BOUNDARY: &str = "FlashDictationBoundary-7f3a9e2b";

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// Safe dynamic whisper encoder audio context (`DictationMetrics.whisperAudioContextFrames`).
/// Returns `None` for clips >= 25 s so whisper uses the full 1500-frame context.
pub fn audio_context_frames(duration_seconds: f64) -> Option<i32> {
    if !duration_seconds.is_finite()
        || duration_seconds <= 0.0
        || duration_seconds >= REDUCED_AUDIO_CONTEXT_MAX_DURATION
    {
        return None;
    }
    let raw = ((duration_seconds + AUDIO_CONTEXT_SAFETY_MARGIN) * AUDIO_FRAMES_PER_SECOND
        / AUDIO_CONTEXT_FRAME_ROUNDING)
        .ceil()
        * AUDIO_CONTEXT_FRAME_ROUNDING;
    Some((raw as i32).clamp(AUDIO_CONTEXT_MINIMUM_FRAMES, FULL_AUDIO_CONTEXT_FRAMES))
}

/// Resolves the Whisper initial prompt (`WhisperLocalDictationEngine.resolvedPrompt`).
pub fn resolved_prompt(vocabulary: &[String], prompt_override: Option<&str>) -> Option<String> {
    if let Some(trimmed) = prompt_override.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(trimmed.to_owned());
    }
    let joined = vocabulary
        .iter()
        .take(PROMPT_TERM_LIMIT)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    (!joined.is_empty()).then_some(joined)
}

/// Exact `whisper-server` launch arguments (`WhisperServerManager.serverArguments`).
pub fn server_arguments(model_path: &Path, port: u16, threads: usize) -> Vec<String> {
    vec![
        "-m".to_owned(),
        model_path.to_string_lossy().into_owned(),
        "--host".to_owned(),
        LOOPBACK_HOST.to_owned(),
        "--port".to_owned(),
        port.to_string(),
        "-t".to_owned(),
        threads.max(1).to_string(),
        "-bs".to_owned(),
        "1".to_owned(),
        "-bo".to_owned(),
        "1".to_owned(),
        "-fa".to_owned(),
        "-nt".to_owned(),
    ]
}

/// Exact `whisper-cli` arguments (`WhisperLocalDictationEngine.arguments`).
pub fn cli_arguments(
    model_path: &Path,
    wav_path: &Path,
    output_base: &Path,
    language: &str,
    duration_seconds: f64,
    prompt: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "-m".to_owned(),
        model_path.to_string_lossy().into_owned(),
        "-f".to_owned(),
        wav_path.to_string_lossy().into_owned(),
        "-l".to_owned(),
        language.to_owned(),
        "-nt".to_owned(),
        "-np".to_owned(),
        "-bs".to_owned(),
        "1".to_owned(),
        "-bo".to_owned(),
        "1".to_owned(),
        "-fa".to_owned(),
    ];
    if let Some(frames) = audio_context_frames(duration_seconds) {
        args.push("-ac".to_owned());
        args.push(frames.to_string());
    }
    args.push("-otxt".to_owned());
    args.push("-of".to_owned());
    args.push(output_base.to_string_lossy().into_owned());
    if let Some(p) = prompt.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--prompt".to_owned());
        args.push(p.to_owned());
    }
    args
}

/// Strips blank lines and bracketed/parenthesized non-speech tokens (`WhisperServerManager.normalizedText`).
pub fn normalize_transcript(raw: &str) -> String {
    raw.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            if (trimmed.starts_with('[') && trimmed.ends_with(']'))
                || (trimmed.starts_with('(') && trimmed.ends_with(')'))
            {
                return None;
            }
            Some(trimmed)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Builds a `multipart/form-data` request body for `whisper-server`'s `/inference` endpoint.
pub fn build_inference_multipart(
    wav: &[u8],
    language: &str,
    duration_seconds: f64,
    prompt: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav.len() + 1024);
    let append_field = |buf: &mut Vec<u8>, name: &str, value: &str| {
        buf.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
        buf.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    };

    body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(b"\r\n");

    append_field(&mut body, "response_format", "json");
    append_field(&mut body, "no_timestamps", "true");
    append_field(&mut body, "language", language);
    append_field(&mut body, "beam_size", "1");
    append_field(&mut body, "best_of", "1");
    append_field(&mut body, "temperature", "0.0");
    if let Some(frames) = audio_context_frames(duration_seconds) {
        append_field(&mut body, "audio_ctx", &frames.to_string());
    }
    if let Some(p) = prompt.map(str::trim).filter(|s| !s.is_empty()) {
        append_field(&mut body, "prompt", p);
    }
    body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}--\r\n").as_bytes());
    body
}

struct ServerProcess {
    child: Child,
    port: u16,
    model: WhisperModelSize,
    last_used: Instant,
}

struct ServerState {
    process: Option<ServerProcess>,
    starting: bool,
    stopped_all: bool,
}

/// Manages a single warm `whisper-server` bound strictly to `127.0.0.1` with a 300 s idle timer.
#[derive(Clone)]
pub struct WhisperServerManager {
    models: WhisperModelManager,
    state: Arc<(Mutex<ServerState>, Condvar)>,
    idle_thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl WhisperServerManager {
    pub fn new(models: WhisperModelManager) -> Self {
        Self {
            models,
            state: Arc::new((
                Mutex::new(ServerState {
                    process: None,
                    starting: false,
                    stopped_all: false,
                }),
                Condvar::new(),
            )),
            idle_thread: Arc::new(Mutex::new(None)),
        }
    }

    /// Lazily warms `whisper-server` on a background thread while the user speaks.
    pub fn warm_up(&self, model: WhisperModelSize) {
        if self.models.server_binary_path().is_none() || !self.models.is_installed(model) {
            return;
        }
        let mgr = self.clone();
        let _ = thread::Builder::new()
            .name("flash-whisper-warm".to_owned())
            .spawn(move || {
                let _ = mgr.ensure_ready(model, &AtomicBool::new(false));
            });
    }

    /// Stops the warm server if the active model changed.
    pub fn model_changed(&self, next: WhisperModelSize) {
        let should_stop = self
            .state
            .0
            .lock()
            .ok()
            .and_then(|s| s.process.as_ref().map(|p| p.model != next))
            .unwrap_or(false);
        if should_stop {
            self.stop();
        }
    }

    /// Stops the warm server if it currently holds `deleted`.
    pub fn model_deleted(&self, deleted: WhisperModelSize) {
        let should_stop = self
            .state
            .0
            .lock()
            .ok()
            .and_then(|s| s.process.as_ref().map(|p| p.model == deleted))
            .unwrap_or(false);
        if should_stop {
            self.stop();
        }
    }

    /// Stops `whisper-server` immediately and joins the idle reaper thread.
    pub fn stop(&self) {
        let child = {
            let (lock, cvar) = &*self.state;
            let Ok(mut st) = lock.lock() else {
                return;
            };
            st.starting = false;
            cvar.notify_all();
            st.process.take().map(|p| p.child)
        };
        if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// Permanently stops the server and its idle monitor thread on app exit.
    pub fn shutdown(&self) {
        let child = {
            let (lock, cvar) = &*self.state;
            let Ok(mut st) = lock.lock() else {
                return;
            };
            st.stopped_all = true;
            st.starting = false;
            cvar.notify_all();
            st.process.take().map(|p| p.child)
        };
        if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Ok(mut g) = self.idle_thread.lock()
            && let Some(h) = g.take()
        {
            let _ = h.join();
        }
    }

    /// Attempts transcription through the warm `whisper-server`; returns `None` on any failure
    /// so the caller falls back to `whisper-cli`.
    pub fn transcribe(
        &self,
        pcm: &[u8],
        model: WhisperModelSize,
        language: &str,
        prompt: Option<&str>,
        cancel: &AtomicBool,
    ) -> Option<String> {
        if pcm.is_empty()
            || cancel.load(Ordering::Acquire)
            || self.models.server_binary_path().is_none()
            || !self.models.is_installed(model)
        {
            return None;
        }
        let port = self.ensure_ready(model, cancel)?;
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let wav = wav_bytes(pcm, SAMPLE_RATE, 1);
        let duration = (pcm.len() / 2) as f64 / f64::from(SAMPLE_RATE);
        let body = build_inference_multipart(&wav, language, duration, prompt);

        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(SERVER_INFERENCE_TIMEOUT))
            .build()
            .new_agent();
        let url = format!("http://{LOOPBACK_HOST}:{port}/inference");
        let content_type = format!("multipart/form-data; boundary={MULTIPART_BOUNDARY}");
        let resp = agent
            .post(&url)
            .header("Content-Type", &content_type)
            .send(&body[..])
            .ok();
        let Some(resp) = resp else {
            self.stop();
            return None;
        };
        if !resp.status().is_success() {
            self.stop();
            return None;
        }
        let mut raw = Vec::new();
        if resp
            .into_body()
            .into_reader()
            .take(MAX_RESPONSE_BYTES)
            .read_to_end(&mut raw)
            .is_err()
        {
            self.stop();
            return None;
        }
        let val: serde_json::Value = serde_json::from_slice(&raw).ok()?;
        let text = val.get("text")?.as_str()?;
        self.touch();
        Some(normalize_transcript(text))
    }

    fn touch(&self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut st) = lock.lock()
            && let Some(ref mut proc) = st.process
        {
            proc.last_used = Instant::now();
            cvar.notify_all();
        }
    }

    fn ensure_ready(&self, model: WhisperModelSize, cancel: &AtomicBool) -> Option<u16> {
        let (lock, cvar) = &*self.state;
        let stale_child = {
            let mut st = lock.lock().ok()?;
            if st.stopped_all || cancel.load(Ordering::Acquire) {
                return None;
            }
            let starting = st.starting;
            if let Some(ref mut proc) = st.process {
                let alive = matches!(proc.child.try_wait(), Ok(None));
                if alive && proc.model == model && !starting {
                    proc.last_used = Instant::now();
                    return Some(proc.port);
                }
                if !alive || proc.model != model {
                    st.starting = false;
                    st.process.take().map(|p| p.child)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(mut c) = stale_child {
            let _ = c.kill();
            let _ = c.wait();
        }

        // Wait if another thread is currently starting the same model.
        let we_start = {
            let mut st = lock.lock().ok()?;
            while st.starting && !st.stopped_all && !cancel.load(Ordering::Acquire) {
                let (next, _) = cvar.wait_timeout(st, Duration::from_millis(50)).ok()?;
                st = next;
            }
            if st.stopped_all || cancel.load(Ordering::Acquire) {
                return None;
            }
            if let Some(ref mut proc) = st.process
                && proc.model == model
                && matches!(proc.child.try_wait(), Ok(None))
            {
                proc.last_used = Instant::now();
                return Some(proc.port);
            }
            st.starting = true;
            true
        };
        if !we_start {
            return None;
        }

        let Some(binary) = self.models.server_binary_path() else {
            self.finish_starting(false);
            return None;
        };
        let Some(port) = find_ephemeral_loopback_port() else {
            self.finish_starting(false);
            return None;
        };
        let cpus = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);
        let threads = (cpus / 2).clamp(2, 8);
        let args = server_arguments(&self.models.model_path(model), port, threads);
        let Ok(child) = Command::new(binary)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            self.finish_starting(false);
            return None;
        };

        {
            let Ok(mut st) = lock.lock() else {
                return None;
            };
            if st.stopped_all || cancel.load(Ordering::Acquire) {
                st.starting = false;
                cvar.notify_all();
                drop(st);
                let mut c = child;
                let _ = c.kill();
                let _ = c.wait();
                return None;
            }
            st.process = Some(ServerProcess {
                child,
                port,
                model,
                last_used: Instant::now(),
            });
        }

        let ready = self.wait_until_healthy(port, cancel);
        if !ready {
            self.stop();
            return None;
        }
        self.finish_starting(true);
        self.ensure_idle_reaper();
        Some(port)
    }

    fn finish_starting(&self, touch: bool) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut st) = lock.lock() {
            st.starting = false;
            if touch && let Some(ref mut proc) = st.process {
                proc.last_used = Instant::now();
            }
            cvar.notify_all();
        }
    }

    fn wait_until_healthy(&self, port: u16, cancel: &AtomicBool) -> bool {
        let deadline = Instant::now() + SERVER_STARTUP_TIMEOUT;
        let url = format!("http://{LOOPBACK_HOST}:{port}/health");
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(HEALTH_REQUEST_TIMEOUT))
            .build()
            .new_agent();

        while Instant::now() < deadline {
            if cancel.load(Ordering::Acquire) {
                return false;
            }
            let alive = self
                .state
                .0
                .lock()
                .ok()
                .and_then(|mut s| {
                    s.process
                        .as_mut()
                        .map(|p| matches!(p.child.try_wait(), Ok(None)))
                })
                .unwrap_or(false);
            if !alive {
                return false;
            }
            if let Ok(resp) = agent.get(&url).call()
                && resp.status().as_u16() == 200
            {
                return true;
            }
            thread::sleep(HEALTH_POLL_INTERVAL);
        }
        false
    }

    fn ensure_idle_reaper(&self) {
        let Ok(mut slot) = self.idle_thread.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        let state = Arc::clone(&self.state);
        *slot = thread::Builder::new()
            .name("flash-whisper-idle".to_owned())
            .spawn(move || {
                let (lock, cvar) = &*state;
                loop {
                    let expired_child = {
                        let Ok(mut st) = lock.lock() else {
                            break;
                        };
                        if st.stopped_all {
                            break;
                        }
                        if let Some(ref proc) = st.process {
                            let elapsed = proc.last_used.elapsed();
                            if elapsed >= SERVER_IDLE_TIMEOUT {
                                st.process.take().map(|p| p.child)
                            } else {
                                let wait = SERVER_IDLE_TIMEOUT - elapsed;
                                let _ = cvar.wait_timeout(st, wait);
                                continue;
                            }
                        } else {
                            drop(cvar.wait(st));
                            continue;
                        }
                    };
                    if let Some(mut c) = expired_child {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                }
            })
            .ok();
    }
}

fn find_ephemeral_loopback_port() -> Option<u16> {
    let listener = TcpListener::bind((LOOPBACK_HOST, 0)).ok()?;
    listener.local_addr().ok().map(|addr| addr.port())
}

/// Transcribes 16 kHz mono s16le PCM using the warm server first, falling back to `whisper-cli`.
pub fn transcribe_local(
    pcm: &[u8],
    model: WhisperModelSize,
    language: &str,
    prompt: Option<&str>,
    models: &WhisperModelManager,
    server: &WhisperServerManager,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if pcm.is_empty() || cancel.load(Ordering::Acquire) {
        return Ok(String::new());
    }
    if let Some(err) = models.readiness_error(model) {
        return Err(err);
    }
    let whisper_lang = if model == WhisperModelSize::Tiny {
        "en"
    } else {
        language
    };
    if let Some(text) = server.transcribe(pcm, model, whisper_lang, prompt, cancel) {
        return Ok(text);
    }
    if cancel.load(Ordering::Acquire) {
        return Ok(String::new());
    }
    transcribe_with_cli(pcm, model, whisper_lang, prompt, models, cancel)
}

fn transcribe_with_cli(
    pcm: &[u8],
    model: WhisperModelSize,
    language: &str,
    prompt: Option<&str>,
    models: &WhisperModelManager,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let Some(binary) = models.cli_binary_path() else {
        return Err(
            "Dictation requires whisper-cpp (whisper-cli or whisper-server), which is not installed."
                .to_owned(),
        );
    };
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("flash-dictation-{}-{seq}", std::process::id()));
    let wav_path = base.with_extension("wav");
    let txt_path = base.with_extension("txt");
    let _guard = TempArtifacts {
        wav: wav_path.clone(),
        txt: txt_path.clone(),
    };

    let wav = wav_bytes(pcm, SAMPLE_RATE, 1);
    fs::write(&wav_path, &wav)
        .map_err(|_| "The recording could not be saved for whisper.cpp.".to_owned())?;

    let duration = (pcm.len() / 2) as f64 / f64::from(SAMPLE_RATE);
    let args = cli_arguments(
        &models.model_path(model),
        &wav_path,
        &base,
        language,
        duration,
        prompt,
    );
    let mut child = Command::new(binary)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "whisper-cli could not be started.".to_owned())?;

    let deadline = Instant::now() + CLI_TIMEOUT;
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(String::new());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("whisper-cli took too long and was stopped.".to_owned());
            }
            Ok(None) => thread::sleep(CLI_POLL_INTERVAL),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("whisper-cli could not transcribe the recording.".to_owned());
            }
        }
    };

    if !status.success() {
        return Err("whisper-cli could not transcribe the recording.".to_owned());
    }
    let output = fs::read_to_string(&txt_path)
        .map_err(|_| "whisper-cli could not transcribe the recording.".to_owned())?;
    Ok(normalize_transcript(&output))
}

struct TempArtifacts {
    wav: PathBuf,
    txt: PathBuf,
}

impl Drop for TempArtifacts {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.wav);
        let _ = fs::remove_file(&self.txt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_dynamic_audio_context_frames() {
        assert_eq!(audio_context_frames(0.0), None);
        assert_eq!(audio_context_frames(25.0), None);
        assert_eq!(audio_context_frames(30.0), None);
        // 1.0 s + 1.5 s margin = 2.5 s * 50 = 125 frames -> rounded up to 64 step = 128.
        assert_eq!(audio_context_frames(1.0), Some(128));
        // 5.0 s + 1.5 s = 6.5 s * 50 = 325 -> rounded up to 64 step = 384.
        assert_eq!(audio_context_frames(5.0), Some(384));
    }

    #[test]
    fn builds_expected_server_and_cli_arguments() {
        let s_args = server_arguments(Path::new("/m/ggml-base.bin"), 41234, 4);
        assert_eq!(
            s_args,
            vec![
                "-m",
                "/m/ggml-base.bin",
                "--host",
                "127.0.0.1",
                "--port",
                "41234",
                "-t",
                "4",
                "-bs",
                "1",
                "-bo",
                "1",
                "-fa",
                "-nt"
            ]
        );
        let c_args = cli_arguments(
            Path::new("/m/ggml-base.bin"),
            Path::new("/t/a.wav"),
            Path::new("/t/a"),
            "tr",
            3.0,
            Some("Rust, Hyprland"),
        );
        assert!(c_args.contains(&"-l".to_owned()));
        assert!(c_args.contains(&"tr".to_owned()));
        assert!(c_args.contains(&"-ac".to_owned()));
        assert!(c_args.contains(&"--prompt".to_owned()));
        assert!(c_args.contains(&"Rust, Hyprland".to_owned()));
    }

    #[test]
    fn normalizes_transcript_and_strips_blank_tokens() {
        assert_eq!(
            normalize_transcript(" [BLANK_AUDIO] \nHello world\n(music)\nNext line "),
            "Hello world Next line"
        );
        assert_eq!(normalize_transcript("[SOUND]\n(laughter)"), "");
    }

    #[test]
    fn formats_multipart_inference_body() {
        let body = build_inference_multipart(b"RIFF", "tr", 2.0, Some("Valkey"));
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"file\"; filename=\"audio.wav\""));
        assert!(text.contains("name=\"language\"\r\n\r\ntr\r\n"));
        assert!(text.contains("name=\"audio_ctx\"\r\n\r\n192\r\n"));
        assert!(text.contains("name=\"prompt\"\r\n\r\nValkey\r\n"));
    }
}
