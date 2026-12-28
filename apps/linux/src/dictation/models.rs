//! Local whisper.cpp model management under `<data_dir>/models/whisper/`:
//! listing, user-initiated download with progress/cancel, SHA-1 verification, deletion,
//! binary discovery (`whisper-cli` / `whisper-server`), and microphone selection storage.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::tools::helpers::{find_program, load_json, save_json};

use super::WhisperModelSize;
use super::sha1::file_sha1_hex;

/// `DictationMetrics.swift`: `percentScale = 100`.
const PERCENT_SCALE: f64 = 100.0;
/// Streaming copy chunk size (64 KiB) for bounded memory during model download.
const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;
/// Hard cap on downloaded model size (1 GiB) so a misbehaving server cannot exhaust disk space.
const MAX_MODEL_BYTES: u64 = 1024 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const PREFS_FILE: &str = "dictation-linux.json";

/// Immutable snapshot of model install / download / binary state for Settings.
#[derive(Debug, Clone, Default)]
pub struct ModelsSnapshot {
    pub installed: HashSet<WhisperModelSize>,
    pub downloading: HashSet<WhisperModelSize>,
    pub progress: HashMap<WhisperModelSize, f64>,
    pub has_cli: bool,
    pub has_server: bool,
}

/// Download progress or completion event sent back to the GTK main thread.
#[derive(Debug, Clone)]
pub enum ModelEvent {
    Progress {
        size: WhisperModelSize,
        fraction: f64,
    },
    Finished {
        size: WhisperModelSize,
        error: Option<String>,
        cancelled: bool,
    },
}

struct ActiveDownload {
    cancel: Arc<AtomicBool>,
    fraction: f64,
}

/// Manages optional GGML model files under `<data_dir>/models/whisper/`.
/// Downloads start only when explicitly requested by the user.
#[derive(Clone)]
pub struct WhisperModelManager {
    root: PathBuf,
    active: Arc<Mutex<HashMap<WhisperModelSize, ActiveDownload>>>,
}

impl WhisperModelManager {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("models").join("whisper"),
            active: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn model_path(&self, size: WhisperModelSize) -> PathBuf {
        self.root.join(size.file_name())
    }

    pub fn is_installed(&self, size: WhisperModelSize) -> bool {
        self.model_path(size).is_file()
    }

    /// Finds `whisper-cli` placed beside the models first, then on `PATH` (Arch: `whisper-cpp`).
    pub fn cli_binary_path(&self) -> Option<PathBuf> {
        find_binary_beside_or_path(&self.root, "whisper-cli")
    }

    /// Finds `whisper-server` placed beside the models first, then on `PATH` (Arch: `whisper-cpp`).
    pub fn server_binary_path(&self) -> Option<PathBuf> {
        find_binary_beside_or_path(&self.root, "whisper-server")
    }

    pub fn snapshot(&self) -> ModelsSnapshot {
        let mut installed = HashSet::new();
        for &s in WhisperModelSize::ALL {
            if self.is_installed(s) {
                installed.insert(s);
            }
        }
        let mut downloading = HashSet::new();
        let mut progress = HashMap::new();
        if let Ok(map) = self.active.lock() {
            for (&size, dl) in map.iter() {
                downloading.insert(size);
                progress.insert(size, dl.fraction);
            }
        }
        ModelsSnapshot {
            installed,
            downloading,
            progress,
            has_cli: self.cli_binary_path().is_some(),
            has_server: self.server_binary_path().is_some(),
        }
    }

    /// Checks whether dictation can run with `size` before opening the microphone.
    pub fn readiness_error(&self, size: WhisperModelSize) -> Option<String> {
        if self.cli_binary_path().is_none() && self.server_binary_path().is_none() {
            return Some(
                "Dictation requires whisper-cpp (whisper-server or whisper-cli), which is not installed."
                    .to_owned(),
            );
        }
        if !self.is_installed(size) {
            return Some(format!(
                "The {} whisper model is not downloaded; download it in Settings > Dictation.",
                size.as_str()
            ));
        }
        None
    }

    /// Cancels any active download for `size` and removes the installed model file if present.
    pub fn delete(&self, size: WhisperModelSize) -> Result<(), String> {
        self.cancel_download(size);
        let path = self.model_path(size);
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|_| format!("The {} model could not be deleted.", size.as_str()))?;
        }
        Ok(())
    }

    /// Signals cancellation for an in-flight download of `size`.
    pub fn cancel_download(&self, size: WhisperModelSize) {
        if let Ok(map) = self.active.lock()
            && let Some(dl) = map.get(&size)
        {
            dl.cancel.store(true, Ordering::Release);
        }
    }

    /// Cancels all in-flight downloads (used on app shutdown).
    pub fn cancel_all(&self) {
        if let Ok(map) = self.active.lock() {
            for dl in map.values() {
                dl.cancel.store(true, Ordering::Release);
            }
        }
    }

    /// Starts a single-flight user-initiated download for `size` on a background thread.
    /// Emits progress (throttled per whole percent) and completion via `on_event`.
    pub fn start_download(
        &self,
        size: WhisperModelSize,
        on_event: impl Fn(ModelEvent) + Send + 'static,
    ) -> Result<(), String> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut map = self
                .active
                .lock()
                .map_err(|_| "Could not start model download.".to_owned())?;
            if map.contains_key(&size) {
                return Ok(());
            }
            map.insert(
                size,
                ActiveDownload {
                    cancel: Arc::clone(&cancel),
                    fraction: 0.0,
                },
            );
        }
        on_event(ModelEvent::Progress {
            size,
            fraction: 0.0,
        });

        let root = self.root.clone();
        let active = Arc::clone(&self.active);
        let target = self.model_path(size);
        let spawned = thread::Builder::new()
            .name(format!("flash-whisper-dl-{}", size.as_str()))
            .spawn(move || {
                let outcome = download_and_verify(&root, &target, size, &cancel, |fraction| {
                    if let Ok(mut map) = active.lock()
                        && let Some(dl) = map.get_mut(&size)
                    {
                        dl.fraction = fraction;
                    }
                    on_event(ModelEvent::Progress { size, fraction });
                });
                if let Ok(mut map) = active.lock() {
                    map.remove(&size);
                }
                match outcome {
                    Ok(()) => on_event(ModelEvent::Finished {
                        size,
                        error: None,
                        cancelled: false,
                    }),
                    Err(DownloadErr::Cancelled) => on_event(ModelEvent::Finished {
                        size,
                        error: Some(format!(
                            "The {} model download was cancelled.",
                            size.as_str()
                        )),
                        cancelled: true,
                    }),
                    Err(DownloadErr::Failed(msg)) => on_event(ModelEvent::Finished {
                        size,
                        error: Some(msg),
                        cancelled: false,
                    }),
                }
            });

        if spawned.is_err() {
            if let Ok(mut map) = self.active.lock() {
                map.remove(&size);
            }
            return Err("Could not start the model download worker.".to_owned());
        }
        Ok(())
    }
}

enum DownloadErr {
    Cancelled,
    Failed(String),
}

fn download_and_verify(
    root: &Path,
    target: &Path,
    size: WhisperModelSize,
    cancel: &AtomicBool,
    on_progress: impl Fn(f64),
) -> Result<(), DownloadErr> {
    if cancel.load(Ordering::Acquire) {
        return Err(DownloadErr::Cancelled);
    }
    fs::create_dir_all(root).map_err(|_| {
        DownloadErr::Failed(format!(
            "The {} model folder could not be created.",
            size.as_str()
        ))
    })?;
    let tmp = root.join(format!(".tmp-{}-{}", size.file_name(), std::process::id()));
    let _cleanup = TempFileGuard(tmp.clone());

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .max_redirects(5)
        .build()
        .new_agent();
    let resp = agent
        .get(size.download_url())
        .header(
            "User-Agent",
            "FlashLauncher/1.0 (https://github.com/emresimseeek/flash-launcher)",
        )
        .call()
        .map_err(|_| {
            DownloadErr::Failed(format!(
                "The {} model could not be downloaded.",
                size.as_str()
            ))
        })?;
    if !resp.status().is_success() {
        return Err(DownloadErr::Failed(format!(
            "The model server answered {}.",
            resp.status().as_u16()
        )));
    }
    let expected = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if expected > MAX_MODEL_BYTES {
        return Err(DownloadErr::Failed(
            "The model file exceeded the allowed size limit.".to_owned(),
        ));
    }

    let mut out = File::create(&tmp).map_err(|_| {
        DownloadErr::Failed(format!("The {} model could not be saved.", size.as_str()))
    })?;
    let mut reader = resp.into_body().into_reader();
    let mut buf = vec![0u8; DOWNLOAD_CHUNK_BYTES];
    let mut written: u64 = 0;
    let mut last_percent: i32 = -1;

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(DownloadErr::Cancelled);
        }
        let n = reader.read(&mut buf).map_err(|_| {
            DownloadErr::Failed(format!(
                "The {} model could not be downloaded.",
                size.as_str()
            ))
        })?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > MAX_MODEL_BYTES {
            return Err(DownloadErr::Failed(
                "The model file exceeded the allowed size limit.".to_owned(),
            ));
        }
        out.write_all(&buf[..n]).map_err(|_| {
            DownloadErr::Failed(format!("The {} model could not be saved.", size.as_str()))
        })?;
        if expected > 0 {
            let fraction = (written as f64 / expected as f64).clamp(0.0, 1.0);
            let percent = (fraction * PERCENT_SCALE).floor() as i32;
            if percent > last_percent {
                last_percent = percent;
                on_progress(fraction);
            }
        }
    }
    out.flush().map_err(|_| {
        DownloadErr::Failed(format!("The {} model could not be saved.", size.as_str()))
    })?;
    drop(out);

    if cancel.load(Ordering::Acquire) {
        return Err(DownloadErr::Cancelled);
    }
    let digest = file_sha1_hex(&tmp).map_err(|_| {
        DownloadErr::Failed(format!(
            "The {} model checksum could not be verified.",
            size.as_str()
        ))
    })?;
    if digest != size.sha1() {
        return Err(DownloadErr::Failed(format!(
            "The downloaded {} model failed its checksum and was deleted.",
            size.as_str()
        )));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(DownloadErr::Cancelled);
    }
    fs::rename(&tmp, target).map_err(|_| {
        DownloadErr::Failed(format!("The {} model could not be saved.", size.as_str()))
    })?;
    Ok(())
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn find_binary_beside_or_path(root: &Path, name: &str) -> Option<PathBuf> {
    let beside = root.join(name);
    if beside.is_file() && is_executable(&beside) {
        return Some(beside);
    }
    find_program(name)
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Loads the optional Linux-specific microphone selection (`None` = system default).
pub fn load_input_device(data_dir: &Path) -> Option<String> {
    let val = load_json(data_dir, PREFS_FILE)?;
    val.get("input_device")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Saves the optional Linux-specific microphone selection (`None` = system default).
pub fn save_input_device(data_dir: &Path, device: Option<&str>) -> Result<(), String> {
    let clean = device.map(str::trim).filter(|s| !s.is_empty());
    let val = serde_json::json!({
        "input_device": clean,
    });
    save_json(data_dir, PREFS_FILE, &val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_specs_match_macos_reference() {
        assert_eq!(WhisperModelSize::Tiny.file_name(), "ggml-tiny.en.bin");
        assert_eq!(
            WhisperModelSize::Tiny.sha1(),
            "c78c86eb1a8faa21b369bcd33207cc90d64ae9df"
        );
        assert_eq!(WhisperModelSize::Base.file_name(), "ggml-base.bin");
        assert_eq!(
            WhisperModelSize::Base.sha1(),
            "465707469ff3a37a2b9b8d8f89f2f99de7299dac"
        );
        assert_eq!(WhisperModelSize::Small.file_name(), "ggml-small.bin");
        assert_eq!(
            WhisperModelSize::Small.sha1(),
            "55356645c2b361a969dfd0ef2c5a50d530afd8d5"
        );
        assert_eq!(
            WhisperModelSize::Base.download_url(),
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin"
        );
    }

    #[test]
    fn readiness_error_reports_missing_model_clearly() {
        let dir = std::env::temp_dir().join(format!("flash-dict-models-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mgr = WhisperModelManager::new(&dir);
        let err = mgr.readiness_error(WhisperModelSize::Base).unwrap();
        assert!(err.contains("whisper-cpp") || err.contains("not downloaded"));
        let _ = fs::remove_dir_all(&dir);
    }
}
