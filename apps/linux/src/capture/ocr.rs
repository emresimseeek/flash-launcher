//! Bounded `tesseract` OCR runner (Turkish and English preferred) executed strictly off the GTK thread.
//! Never logs image paths or recognized text.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use flash_core::abi::{ImageTextLevel, ImageTextPurpose, ImageTextRequest, ImageTextStatus};
use flash_core::{Action, Core};

use crate::panel::{show_status_from_worker, spawn_worker, with_app_state};

const OCR_TIMEOUT_ACCURATE: Duration = Duration::from_secs(30);
const OCR_TIMEOUT_FAST: Duration = Duration::from_secs(20);
const LANG_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OCR_OUTPUT_BYTES: usize = 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(25);

pub const MISSING_TESSERACT_MSG: &str = "Install tesseract with English and Turkish language data (e.g. tesseract-ocr, tesseract-data-eng, tesseract-data-tur).";

static CACHED_LANG: OnceLock<Mutex<Option<String>>> = OnceLock::new();

/// Selects the best `-l` language argument from `tesseract --list-langs` output.
pub fn pick_language_from_list(list_output: &str) -> Option<String> {
    let mut has_tur = false;
    let mut has_eng = false;
    let mut first_other: Option<String> = None;
    for line in list_output.lines() {
        let code = line.trim();
        if code.is_empty() || code.starts_with("List of available languages") || code == "osd" {
            continue;
        }
        if code == "tur" {
            has_tur = true;
        } else if code == "eng" {
            has_eng = true;
        } else if first_other.is_none() {
            first_other = Some(code.to_owned());
        }
    }
    match (has_tur, has_eng) {
        (true, true) => Some("tur+eng".to_owned()),
        (true, false) => Some("tur".to_owned()),
        (false, true) => Some("eng".to_owned()),
        (false, false) => first_other,
    }
}

fn detect_language() -> Result<String, String> {
    let cache = CACHED_LANG.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some(ref lang) = *guard
    {
        return Ok(lang.clone());
    }
    let output = run_bounded(
        Command::new("tesseract").arg("--list-langs"),
        LANG_PROBE_TIMEOUT,
        64 * 1024,
    )
    .map_err(|err| match err {
        RunError::MissingBinary => MISSING_TESSERACT_MSG.to_owned(),
        RunError::Timeout => "tesseract timed out while listing languages.".to_owned(),
        RunError::Failed(msg) => msg,
    })?;
    let lang = pick_language_from_list(&output).ok_or_else(|| MISSING_TESSERACT_MSG.to_owned())?;
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(lang.clone());
    }
    Ok(lang)
}

/// Runs `tesseract` synchronously on a worker thread with a hard deadline and byte cap.
pub fn recognize_file(path: &Path, fast: bool) -> Result<String, String> {
    let lang = detect_language()?;
    let timeout = if fast {
        OCR_TIMEOUT_FAST
    } else {
        OCR_TIMEOUT_ACCURATE
    };
    let mut cmd = Command::new("tesseract");
    cmd.arg(path)
        .arg("stdout")
        .args(["-l", &lang])
        .args(["--psm", "3"]);
    let text = run_bounded(&mut cmd, timeout, MAX_OCR_OUTPUT_BYTES).map_err(|err| match err {
        RunError::MissingBinary => MISSING_TESSERACT_MSG.to_owned(),
        RunError::Timeout => "Text recognition timed out.".to_owned(),
        RunError::Failed(_) => "Text recognition failed on this image.".to_owned(),
    })?;
    Ok(text.trim().to_owned())
}

/// Handles `Event::ImageTextWanted` off the GTK thread and replies via `core.image_text_recognized`.
pub fn handle_image_text_wanted(core: Arc<Core>, req: ImageTextRequest) {
    let fast = req.level == ImageTextLevel::Fast;
    let is_screen_area = req.purpose == ImageTextPurpose::ScreenArea;
    let request_id = req.request_id;
    let path = std::path::PathBuf::from(&req.path);

    spawn_worker("flash-ocr", move || {
        let outcome = recognize_file(&path, fast);
        if is_screen_area {
            let _ = std::fs::remove_file(&path);
        }
        let (status, text, user_err) = match outcome {
            Ok(t) => (ImageTextStatus::Read, t, None),
            Err(e) => (ImageTextStatus::NotRead, String::new(), Some(e)),
        };
        if let Ok(action) = core.image_text_recognized(request_id, status, &text) {
            if is_screen_area {
                match action {
                    Action::CopyText(copied) => {
                        gtk4::glib::MainContext::default().invoke(move || {
                            with_app_state(move |st| {
                                st.copy_text_own(&copied);
                                st.set_status("Copied text from screen.");
                            });
                        });
                    }
                    Action::ShowMessage(msg) => {
                        show_status_from_worker(user_err.unwrap_or(msg));
                    }
                    _ => {}
                }
            }
        } else if is_screen_area && let Some(msg) = user_err {
            show_status_from_worker(msg);
        }
    });
}

enum RunError {
    MissingBinary,
    Timeout,
    Failed(String),
}

fn run_bounded(cmd: &mut Command, timeout: Duration, max_bytes: usize) -> Result<String, RunError> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                RunError::MissingBinary
            } else {
                RunError::Failed(format!("Could not start tesseract: {e}"))
            }
        })?;

    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || -> Vec<u8> {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stdout {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let remain = max_bytes.saturating_sub(buf.len());
                if remain == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n.min(remain)]);
            }
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err(RunError::Timeout);
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(RunError::Failed(format!("tesseract wait failed: {e}")));
            }
        }
    };
    let bytes = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(RunError::Failed(
            "tesseract exited with an error.".to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_turkish_and_english_when_present() {
        let both = "List of available languages in \"/usr/share/tessdata/\" (3):\neng\nosd\ntur\n";
        assert_eq!(pick_language_from_list(both).as_deref(), Some("tur+eng"));
        assert_eq!(
            pick_language_from_list("eng\nosd\n").as_deref(),
            Some("eng")
        );
        assert_eq!(pick_language_from_list("tur\n").as_deref(), Some("tur"));
        assert_eq!(pick_language_from_list("osd\n"), None);
    }
}
