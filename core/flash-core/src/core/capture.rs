//! Core methods and startup helpers for screen capture and image text recognition.

use std::sync::Arc;

use crate::abi::{ImageTextStatus, PluginId};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::image_text::ImageTextLane;
use crate::plugins::capture::{CaptureMode, CapturePlugin, empty_capture_dir};
use crate::plugins::clipboard::{ClipboardFeatures, image_path};
use crate::plugins::screenshots::ScreenshotsPlugin;
use crate::program_runs::CannedCaptureRunner;
use crate::search::Shared;
use crate::store::native::NativeFeatures;
use crate::writer::WriterHandle;

use super::{Core, CoreConfig, db_dir};

/// Builds `ScreenshotsPlugin`, the dual-lane `ImageTextLane`, and (when `config.capture` is set
/// on macOS) empties `<data>/capture/` and creates `CapturePlugin`.
pub(super) fn build_capture(
    config: &CoreConfig,
    search: &Arc<Shared>,
    clock: &Arc<CoreClock>,
) -> (
    Arc<ScreenshotsPlugin>,
    Arc<ImageTextLane>,
    Option<Arc<CapturePlugin>>,
) {
    let screenshots = Arc::new(ScreenshotsPlugin::new(
        Arc::clone(clock),
        Arc::clone(search),
        config.text_in_images,
    ));
    // The Windows app freezes, annotates and reads the screen itself, so the bit only shows the
    // rows there; the plugin, its screencapture runs and the user OCR lane stay on macOS.
    let is_core_capture = config.capture && cfg!(target_os = "macos");
    let lane = ImageTextLane::new(Arc::clone(search), is_core_capture, config.text_in_images);
    let capture = if is_core_capture {
        empty_capture_dir(&config.data_dir);
        Some(Arc::new(CapturePlugin::new(
            &config.data_dir,
            Arc::clone(&lane),
        )))
    } else {
        None
    };
    (screenshots, lane, capture)
}

pub(super) const fn clipboard_features(config: &CoreConfig) -> ClipboardFeatures {
    ClipboardFeatures {
        clip_actions: config.clip_actions,
        clip_tools: config.clip_tools,
        qr_decode: config.qr_decode,
        qr_codes: config.qr_codes,
        text_in_images: config.text_in_images,
        paste_stack: config.pack16_c,
    }
}

pub(super) const fn native_features(config: &CoreConfig) -> NativeFeatures {
    NativeFeatures {
        integrations: config.integrations,
        packages: config.packages,
        onepassword: config.onepassword,
        bitwarden: config.bitwarden,
        browsers: config.browsers,
        text_in_images: config.text_in_images,
        contacts: config.contacts,
        calendar: config.calendar,
        reminders: config.reminders,
        app_notes: config.app_notes,
    }
}

impl Core {
    /// Wires background OCR handlers, screenshot text readers, clip-wanted writer hook,
    /// `[text_in_images]` switch listener, and startup requeuing of state-1 image clips.
    pub(super) fn attach_image_text(&self, writer: WriterHandle) {
        let db = db_dir(&self.data_dir);
        if let Some(screenshots) = &self.screenshots {
            screenshots.attach_text_store(db, writer.clone(), Arc::clone(&self.image_text));
            let weak_screenshots = Arc::downgrade(screenshots);
            self.image_text
                .set_screenshot_answer_handler(Arc::new(move |answer| {
                    if let Some(plugin) = weak_screenshots.upgrade() {
                        plugin.apply_image_text_answer(answer);
                    }
                }));
        }
        if let Some(clipboard) = &self.clipboard {
            let weak_clipboard = Arc::downgrade(clipboard);
            self.image_text
                .set_clip_answer_handler(Arc::new(move |hash, status, text| {
                    if let Some(plugin) = weak_clipboard.upgrade() {
                        plugin.apply_image_text_answer(hash, status, text);
                    }
                }));
        }
        let weak_lane = Arc::downgrade(&self.image_text);
        let data_dir = self.data_dir.clone();
        writer.set_on_clip_image_wanted(Arc::new(move |hash| {
            if let Some(lane) = weak_lane.upgrade() {
                let _ = lane.enqueue_clip(hash, image_path(&data_dir, &hash));
            }
        }));
        let lane_for_hook = Arc::downgrade(&self.image_text);
        let clip_for_hook = self.clipboard.as_ref().map(Arc::downgrade);
        let shots_for_hook = self.screenshots.as_ref().map(Arc::downgrade);
        let search_for_hook = Arc::clone(&self.search);
        let writer_for_hook = writer;
        self.settings
            .set_text_in_images_hook(Arc::new(move |enabled| {
                if let Some(lane) = lane_for_hook.upgrade() {
                    lane.set_background_enabled(enabled);
                }
                if let Some(clip) = clip_for_hook.as_ref().and_then(std::sync::Weak::upgrade) {
                    clip.set_image_text_enabled(enabled);
                    if !enabled {
                        clip.clear_mirror_image_text();
                    }
                }
                if let Some(shots) = shots_for_hook.as_ref().and_then(std::sync::Weak::upgrade) {
                    shots.set_text_in_images_enabled(enabled);
                }
                if !enabled {
                    let _ = writer_for_hook.clear_all_image_text();
                    search_for_hook.mark_stale();
                }
            }));
        let initial = self.settings.text_in_images_enabled();
        self.image_text.set_background_enabled(initial);
        if let Some(clipboard) = &self.clipboard {
            clipboard.set_image_text_enabled(initial);
        }
        if let Some(screenshots) = &self.screenshots {
            screenshots.set_text_in_images_enabled(initial);
        }
        if self.image_text.is_background_enabled()
            && let Some(clipboard) = &self.clipboard
        {
            for (hash, path) in clipboard.wanted_image_clips() {
                let _ = self.image_text.enqueue_clip(hash, path);
            }
        }
    }

    /// Returns true when `capture:text` must be rejected as already running because the prior
    /// capture still has an active, queued, or unlinking `ScreenArea` OCR request.
    pub(super) fn is_capture_text_busy(&self, plugin_id: u16, stable_id: &str) -> bool {
        plugin_id == PluginId::CAPTURE
            && CaptureMode::from_stable_id(stable_id) == Some(CaptureMode::Text)
            && self.image_text.has_active_screen_area()
    }

    /// Delivers the app's OCR recognition outcome for `request_id` (`Event::ImageTextWanted`),
    /// deletes the temporary capture image before returning, and returns the follow-up action
    /// (`Action::CopyText` or `Action::ShowMessage`).
    ///
    /// Safe from any thread, including inside the event callback.
    pub fn image_text_recognized(
        &self,
        request_id: u64,
        status: ImageTextStatus,
        text: &str,
    ) -> Result<Action, Error> {
        self.refuse_when_closing_lock_free()?;
        self.image_text.finish(request_id, status, text)
    }

    /// Test hook: swaps the capture plugin's program runner for a bytes-only canned double that
    /// writes `png` on `capture:text` (exiting 0) or exits 1 on 0 bytes without spawning any
    /// OS process.
    pub fn test_set_capture_fake(&self, png: &[u8]) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.program_runs
            .set_capture_fake(Arc::new(CannedCaptureRunner::new(png.to_vec())));
        Ok(())
    }
}
