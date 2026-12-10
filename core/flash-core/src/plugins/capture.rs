//! Built-in screen capture plugin (`capture:area`, `capture:copy`, `capture:window`, `capture:screen`,
//! `capture:text`) owning `/usr/sbin/screencapture` runs and `<data>/capture/` cleanup.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flash_plugin_host::{RunOutcome, RunResult, RunSpec};
use flash_search::FoldedQuery;

use crate::abi::{ImageTextPurpose, Pick, PluginId, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::image_text::ImageTextLane;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};

/// Absolute path to macOS's built-in screenshot CLI.
pub const SCREENCAPTURE_PATH: &str = "/usr/sbin/screencapture";
/// Subfolder inside the core data directory holding temporary text-capture images.
pub const CAPTURE_DIR_NAME: &str = "capture";
/// Filename inside `<data>/capture/` written by `capture:text` and deleted once answered.
pub const CAPTURE_TEXT_FILE_NAME: &str = "screen-text.png";
/// Deadline for interactive captures (`area`, `window`, `text`): 5 minutes so a user taking time
/// to drag completes, while a stuck tool still terminates.
pub const CAPTURE_INTERACTIVE_DEADLINE: Duration = Duration::from_mins(5);
/// Deadline for immediate full-screen capture (`capture:screen`): 30 seconds with no interaction.
pub const CAPTURE_SCREEN_DEADLINE: Duration = Duration::from_secs(30);
/// Plugin name prefix used in `capture:<mode>` item keys.
pub const CAPTURE_PLUGIN_NAME: &str = "capture";

/// Capture mode identified by the suffix after `capture:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    /// Interactive mouse selection saved via system screenshot settings (`-i -s -p`).
    Area,
    /// Interactive mouse selection copied straight to the clipboard (`-i -s -c`).
    Copy,
    /// Interactive window selection saved via system screenshot settings (`-i -w -p`).
    Window,
    /// Immediate screen capture saved via system screenshot settings (`-p`).
    Screen,
    /// Interactive selection saved silently to PNG for OCR (`-i -s -x -t png <path>`).
    Text,
}

impl CaptureMode {
    /// Parses a mode suffix from `capture:<mode>`.
    #[must_use]
    pub fn from_stable_id(stable_id: &str) -> Option<Self> {
        match stable_id {
            "area" => Some(Self::Area),
            "copy" => Some(Self::Copy),
            "window" => Some(Self::Window),
            "screen" => Some(Self::Screen),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    /// Runner log purpose string identifying this mode.
    #[must_use]
    pub const fn purpose(self) -> &'static str {
        match self {
            Self::Area => "capture.area",
            Self::Copy => "capture.copy",
            Self::Window => "capture.window",
            Self::Screen => "capture.screen",
            Self::Text => "capture.text",
        }
    }

    /// Maximum runtime allowed for this capture mode.
    #[must_use]
    pub const fn deadline(self) -> Duration {
        match self {
            Self::Area | Self::Copy | Self::Window | Self::Text => CAPTURE_INTERACTIVE_DEADLINE,
            Self::Screen => CAPTURE_SCREEN_DEADLINE,
        }
    }

    /// Exact command-line arguments after `/usr/sbin/screencapture`.
    #[must_use]
    pub fn args(self, text_capture_path: &Path) -> Vec<OsString> {
        match self {
            Self::Area => vec![
                OsString::from("-i"),
                OsString::from("-s"),
                OsString::from("-p"),
            ],
            Self::Copy => vec![
                OsString::from("-i"),
                OsString::from("-s"),
                OsString::from("-c"),
            ],
            Self::Window => vec![
                OsString::from("-i"),
                OsString::from("-w"),
                OsString::from("-p"),
            ],
            Self::Screen => vec![OsString::from("-p")],
            Self::Text => vec![
                OsString::from("-i"),
                OsString::from("-s"),
                OsString::from("-x"),
                OsString::from("-t"),
                OsString::from("png"),
                text_capture_path.as_os_str().to_owned(),
            ],
        }
    }
}

/// Empties `<data>/capture/` if it exists, removing any stale capture artifacts from an earlier run.
pub(crate) fn empty_capture_dir(data_dir: &Path) {
    let dir = data_dir.join(CAPTURE_DIR_NAME);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(err) = removed {
            tracing::warn!(target: "flash::core", kind = ?err.kind(), "failed removing stale capture file");
        }
    }
}

struct CaptureView;

impl PluginView for CaptureView {
    fn search<'v>(&'v self, _q: &mut flash_search::Query<'_>, _out: &mut flash_search::Sink<'v>) {}

    fn row<'a>(
        &'a self,
        _hit: &flash_search::Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        None
    }
}

/// Built-in capture plugin (`PluginId::CAPTURE`) owning `capture:<mode>` program specs and routing.
pub struct CapturePlugin {
    capture_dir: PathBuf,
    text_capture_path: PathBuf,
    image_text: Arc<ImageTextLane>,
    view: Arc<dyn PluginView>,
}

impl CapturePlugin {
    #[must_use]
    pub(crate) fn new(data_dir: &Path, image_text: Arc<ImageTextLane>) -> Self {
        let capture_dir = data_dir.join(CAPTURE_DIR_NAME);
        let text_capture_path = capture_dir.join(CAPTURE_TEXT_FILE_NAME);
        Self {
            capture_dir,
            text_capture_path,
            image_text,
            view: Arc::new(CaptureView),
        }
    }

    /// Path of the temporary PNG written by `capture:text`.
    #[must_use]
    pub fn text_capture_path(&self) -> &Path {
        &self.text_capture_path
    }
}

impl Plugin for CapturePlugin {
    fn id(&self) -> u16 {
        PluginId::CAPTURE
    }

    fn name(&self) -> &'static str {
        CAPTURE_PLUGIN_NAME
    }

    fn scope(&self) -> Scope {
        Scope::Root
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, _scope: Scope, _folded: &FoldedQuery) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.view)
    }

    fn activate(&self, _stable_id: &str, _arg: &str, _pick: Pick) -> Result<Action, Error> {
        Err(Error::NotFound { what: "capture" })
    }

    fn has_program(&self, stable_id: &str) -> bool {
        CaptureMode::from_stable_id(stable_id).is_some()
    }

    fn program(&self, stable_id: &str) -> Option<RunSpec> {
        let mode = CaptureMode::from_stable_id(stable_id)?;
        if mode == CaptureMode::Text && !self.image_text.has_active_screen_area() {
            let _ = std::fs::create_dir_all(&self.capture_dir);
        }
        Some(RunSpec {
            program: PathBuf::from(SCREENCAPTURE_PATH),
            args: mode.args(&self.text_capture_path),
            cwd: None,
            env_add: Vec::new(),
            env_remove: Vec::new(),
            env_secret: Vec::new(),
            deadline: mode.deadline(),
            capture: None,
            purpose: mode.purpose(),
            is_secret: false,
        })
    }

    fn on_program_done(&self, stable_id: &str, result: &RunResult, _duration_ms: u64) -> String {
        if CaptureMode::from_stable_id(stable_id) != Some(CaptureMode::Text) {
            return String::new();
        }
        if result.outcome == RunOutcome::Exited(0) {
            if self.text_capture_path.is_file() {
                self.image_text
                    .enqueue(ImageTextPurpose::ScreenArea, self.text_capture_path.clone());
            }
        } else {
            let _ = std::fs::remove_file(&self.text_capture_path);
        }
        String::new()
    }
}
