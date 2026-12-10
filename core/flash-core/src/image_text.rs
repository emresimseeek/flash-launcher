//! Dual-lane image text recognition queue and text normalization.
//!
//! Keeps at most one user-triggered OCR request (`ScreenArea`, `Accurate`) and at most one
//! background OCR request (`Clip` before `Screenshot`, `Fast`) in flight independently.
//! Normalizes recognized lines before returning follow-up actions or storing text.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::abi::{
    ImageTextLevel, ImageTextPurpose, ImageTextRequest, ImageTextStatus, SettingKind,
};
use crate::action::Action;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule};
use crate::sync::lock;

/// Maximum normalized UTF-8 bytes kept from recognized text (64 KiB): a screen of text is a few
/// KiB, and capping at 64 KiB bounds copied strings and FTS indexing per image.
pub const MAX_IMAGE_TEXT_BYTES: usize = 64 * 1024;
/// Maximum UTF-8 bytes accepted from the app before normalization and truncation (1 MiB): bounds
/// the allocation made inside `image_text_recognized`.
pub const MAX_IMAGE_TEXT_INPUT_BYTES: usize = 1024 * 1024;
/// Status line message shown when a screen-area capture yields no text or could not be read.
pub const EMPTY_IMAGE_TEXT_MESSAGE: &str = "No text found in that area.";

/// `[text_in_images]` settings schema for `config.toml`.
pub static TEXT_IN_IMAGES_SCHEMA: Schema = Schema {
    section: "text_in_images",
    settings: &[SettingDescriptor {
        key: "enabled",
        kind: SettingKind::Bool,
        default: "false",
        doc: "Read the text in copied images and in screenshots on this device, so you can search for it.",
        check: None,
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

/// Normalized background screenshot recognition result delivered to [`crate::plugins::screenshots::ScreenshotsPlugin`].
pub(crate) struct ScreenshotAnswer {
    pub(crate) generation: u64,
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) created_ms: i64,
    pub(crate) status: ImageTextStatus,
    pub(crate) text: String,
}

type ClipAnswerFn = Arc<dyn Fn([u8; 32], ImageTextStatus, String) + Send + Sync>;
type ScreenshotAnswerFn = Arc<dyn Fn(ScreenshotAnswer) + Send + Sync>;

#[derive(Debug, Clone)]
struct QueuedRequest {
    request_id: u64,
    purpose: ImageTextPurpose,
    path: PathBuf,
}

impl QueuedRequest {
    fn as_abi(&self) -> ImageTextRequest {
        ImageTextRequest {
            purpose: self.purpose,
            request_id: self.request_id,
            path: self.path.to_string_lossy().into_owned(),
            level: ImageTextLevel::Accurate,
        }
    }
}

#[derive(Debug, Clone)]
enum BgTarget {
    Clip { hash: [u8; 32] },
    Screenshot { size_bytes: u64, created_ms: i64 },
}

#[derive(Debug, Clone)]
struct BgQueuedRequest {
    request_id: u64,
    generation: u64,
    path: PathBuf,
    target: BgTarget,
}

impl BgQueuedRequest {
    fn purpose(&self) -> ImageTextPurpose {
        match self.target {
            BgTarget::Clip { .. } => ImageTextPurpose::Clip,
            BgTarget::Screenshot { .. } => ImageTextPurpose::Screenshot,
        }
    }

    fn as_abi(&self) -> ImageTextRequest {
        ImageTextRequest {
            purpose: self.purpose(),
            request_id: self.request_id,
            path: self.path.to_string_lossy().into_owned(),
            level: ImageTextLevel::Fast,
        }
    }
}

#[derive(Debug)]
struct LaneState {
    next_id: u64,
    user_in_flight: Option<QueuedRequest>,
    user_queued: VecDeque<QueuedRequest>,
    cleaning_screen_area: bool,
    bg_generation: u64,
    bg_in_flight: Option<BgQueuedRequest>,
    bg_clips: VecDeque<BgQueuedRequest>,
    bg_screenshots: VecDeque<BgQueuedRequest>,
}

impl LaneState {
    const fn new() -> Self {
        Self {
            next_id: 1,
            user_in_flight: None,
            user_queued: VecDeque::new(),
            cleaning_screen_area: false,
            bg_generation: 1,
            bg_in_flight: None,
            bg_clips: VecDeque::new(),
            bg_screenshots: VecDeque::new(),
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn has_clip(&self, hash: &[u8; 32]) -> bool {
        let matches = |req: &BgQueuedRequest| {
            req.generation == self.bg_generation
                && matches!(req.target, BgTarget::Clip { hash: h } if h == *hash)
        };
        self.bg_in_flight.as_ref().is_some_and(matches) || self.bg_clips.iter().any(matches)
    }

    fn has_screenshot(&self, path: &PathBuf) -> bool {
        let matches = |req: &BgQueuedRequest| {
            req.generation == self.bg_generation
                && matches!(req.target, BgTarget::Screenshot { .. })
                && req.path == *path
        };
        self.bg_in_flight.as_ref().is_some_and(matches) || self.bg_screenshots.iter().any(matches)
    }

    fn pop_next_bg(&mut self) -> Option<ImageTextRequest> {
        let next = self
            .bg_clips
            .pop_front()
            .or_else(|| self.bg_screenshots.pop_front())?;
        let abi = next.as_abi();
        self.bg_in_flight = Some(next);
        Some(abi)
    }
}

/// Normalizes recognized text lines in reading order: converts CRLF and lone CR to LF, trims each
/// line on both ends, drops empty lines, and cuts at [`MAX_IMAGE_TEXT_BYTES`] on a UTF-8 char
/// boundary. Rejects inputs over [`MAX_IMAGE_TEXT_INPUT_BYTES`].
pub fn normalize_image_text(raw: &str) -> Result<String, Error> {
    if raw.len() > MAX_IMAGE_TEXT_INPUT_BYTES {
        return Err(Error::InvalidArgument { what: "text" });
    }
    let mut out = String::with_capacity(raw.len().min(MAX_IMAGE_TEXT_BYTES));
    'outer: for segment in raw.split('\n') {
        for line in segment.split('\r') {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !out.is_empty() {
                if out.len() + 1 >= MAX_IMAGE_TEXT_BYTES {
                    break 'outer;
                }
                out.push('\n');
            }
            let remaining = MAX_IMAGE_TEXT_BYTES - out.len();
            if trimmed.len() <= remaining {
                out.push_str(trimmed);
            } else {
                let cut = trimmed.floor_char_boundary(remaining);
                out.push_str(&trimmed[..cut]);
                if cut == 0 && out.ends_with('\n') {
                    out.pop();
                }
                break 'outer;
            }
            if out.len() >= MAX_IMAGE_TEXT_BYTES {
                break 'outer;
            }
        }
    }
    Ok(out)
}

/// Dual-lane queue coordinating `Event::ImageTextWanted` requests and their answers.
///
/// The user lane handles interactive `ScreenArea` captures (`Accurate`), while the background lane
/// handles `Clip` (priority) and `Screenshot` (`Fast`) independently.
pub(crate) struct ImageTextLane {
    user_enabled: bool,
    bg_feature: bool,
    bg_enabled: AtomicBool,
    search: Arc<Shared>,
    state: Mutex<LaneState>,
    on_clip_answer: OnceLock<ClipAnswerFn>,
    on_screenshot_answer: OnceLock<ScreenshotAnswerFn>,
}

impl ImageTextLane {
    #[must_use]
    pub(crate) fn new(search: Arc<Shared>, user_enabled: bool, bg_feature: bool) -> Arc<Self> {
        Arc::new(Self {
            user_enabled,
            bg_feature,
            bg_enabled: AtomicBool::new(false),
            search,
            state: Mutex::new(LaneState::new()),
            on_clip_answer: OnceLock::new(),
            on_screenshot_answer: OnceLock::new(),
        })
    }

    pub(crate) fn set_clip_answer_handler(&self, handler: ClipAnswerFn) {
        let _ = self.on_clip_answer.set(handler);
    }

    pub(crate) fn set_screenshot_answer_handler(&self, handler: ScreenshotAnswerFn) {
        let _ = self.on_screenshot_answer.set(handler);
    }

    /// Enables or disables the background lane. Turning it off drops every waiting background
    /// request and bumps the generation so any late answer for an in-flight request stores nothing.
    pub(crate) fn set_background_enabled(&self, enabled: bool) {
        let active = self.bg_feature && enabled;
        let mut state = lock(&self.state);
        self.bg_enabled.store(active, Ordering::Release);
        if !active {
            state.bg_generation = state.bg_generation.wrapping_add(1);
            state.bg_clips.clear();
            state.bg_screenshots.clear();
        }
    }

    /// Returns whether `generation` matches the current background lane generation.
    #[must_use]
    pub(crate) fn is_background_generation(&self, generation: u64) -> bool {
        lock(&self.state).bg_generation == generation
    }

    #[cfg(test)]
    pub(crate) fn background_generation(&self) -> u64 {
        lock(&self.state).bg_generation
    }

    /// Returns whether the background OCR lane is currently active (opt-in bit and switch on).
    #[must_use]
    pub(crate) fn is_background_enabled(&self) -> bool {
        self.bg_enabled.load(Ordering::Acquire)
    }

    /// Returns whether any `ScreenArea` recognition request is currently active, queued, or
    /// removing its temporary capture file.
    #[must_use]
    pub(crate) fn has_active_screen_area(&self) -> bool {
        if !self.user_enabled {
            return false;
        }
        let state = lock(&self.state);
        state.cleaning_screen_area
            || state
                .user_in_flight
                .as_ref()
                .is_some_and(|item| item.purpose == ImageTextPurpose::ScreenArea)
            || state
                .user_queued
                .iter()
                .any(|item| item.purpose == ImageTextPurpose::ScreenArea)
    }

    /// Enqueues a user-lane recognition request (`Accurate`). Posts `Event::ImageTextWanted`
    /// immediately if no user request is currently awaiting an answer.
    pub(crate) fn enqueue(&self, purpose: ImageTextPurpose, path: PathBuf) -> Option<u64> {
        if !self.user_enabled {
            return None;
        }
        let to_post = {
            let mut state = lock(&self.state);
            let request_id = state.alloc_id();
            let item = QueuedRequest {
                request_id,
                purpose,
                path,
            };
            if state.user_in_flight.is_none() {
                let abi = item.as_abi();
                state.user_in_flight = Some(item);
                Some((request_id, abi))
            } else {
                state.user_queued.push_back(item);
                return Some(request_id);
            }
        };
        if let Some((request_id, abi)) = to_post {
            self.search.post(Notice::ImageTextWanted(abi));
            Some(request_id)
        } else {
            None
        }
    }

    /// Enqueues one copied image clip on the background lane (`Fast`, prioritized ahead of
    /// screenshots).
    pub(crate) fn enqueue_clip(&self, hash: [u8; 32], path: PathBuf) -> Option<u64> {
        if !self.is_background_enabled() {
            return None;
        }
        let to_post = {
            let mut state = lock(&self.state);
            if !self.is_background_enabled() || state.has_clip(&hash) {
                return None;
            }
            let request_id = state.alloc_id();
            let item = BgQueuedRequest {
                request_id,
                generation: state.bg_generation,
                path,
                target: BgTarget::Clip { hash },
            };
            if state.bg_in_flight.is_none() {
                let abi = item.as_abi();
                state.bg_in_flight = Some(item);
                Some((request_id, abi))
            } else {
                state.bg_clips.push_back(item);
                return Some(request_id);
            }
        };
        if let Some((request_id, abi)) = to_post {
            self.search.post(Notice::ImageTextWanted(abi));
            Some(request_id)
        } else {
            None
        }
    }

    /// Enqueues screenshot files (newest first) on the background lane (`Fast`).
    pub(crate) fn enqueue_screenshots(&self, items: Vec<(PathBuf, u64, i64)>) {
        if items.is_empty() || !self.is_background_enabled() {
            return;
        }
        let to_post = {
            let mut state = lock(&self.state);
            if !self.is_background_enabled() {
                return;
            }
            let generation = state.bg_generation;
            for (path, size_bytes, created_ms) in items {
                if state.has_screenshot(&path) {
                    continue;
                }
                let request_id = state.alloc_id();
                state.bg_screenshots.push_back(BgQueuedRequest {
                    request_id,
                    generation,
                    path,
                    target: BgTarget::Screenshot {
                        size_bytes,
                        created_ms,
                    },
                });
            }
            if state.bg_in_flight.is_none() {
                state.pop_next_bg()
            } else {
                None
            }
        };
        if let Some(abi) = to_post {
            self.search.post(Notice::ImageTextWanted(abi));
        }
    }

    /// Drops waiting screenshot requests (called on an empty screenshots feed); any already-posted
    /// screenshot request stays in flight and will still be stored if answered while enabled.
    pub(crate) fn drop_waiting_screenshots(&self) {
        lock(&self.state).bg_screenshots.clear();
    }
}

enum FinishMatch {
    User {
        finished: QueuedRequest,
        next: Option<ImageTextRequest>,
    },
    Bg {
        finished: BgQueuedRequest,
        should_store: bool,
        next: Option<ImageTextRequest>,
    },
}

impl ImageTextLane {
    fn take_matching_in_flight(&self, request_id: u64) -> Option<FinishMatch> {
        let mut state = lock(&self.state);
        if let Some(finished) = state
            .user_in_flight
            .take_if(|item| item.request_id == request_id)
        {
            if finished.purpose == ImageTextPurpose::ScreenArea {
                state.cleaning_screen_area = true;
            }
            let next = state.user_queued.pop_front().map(|item| {
                let abi = item.as_abi();
                state.user_in_flight = Some(item);
                abi
            });
            return Some(FinishMatch::User { finished, next });
        }
        if let Some(finished) = state
            .bg_in_flight
            .take_if(|item| item.request_id == request_id)
        {
            let active = self.is_background_enabled();
            let should_store = active && finished.generation == state.bg_generation;
            let next = if active { state.pop_next_bg() } else { None };
            return Some(FinishMatch::Bg {
                finished,
                should_store,
                next,
            });
        }
        None
    }

    /// Records the app's recognition result for `request_id`, posts the next queued request of
    /// that lane (if any), and returns the action for the app to perform.
    pub(crate) fn finish(
        &self,
        request_id: u64,
        status: ImageTextStatus,
        text: &str,
    ) -> Result<Action, Error> {
        let normalized = match status {
            ImageTextStatus::Read => normalize_image_text(text)?,
            ImageTextStatus::NotRead => {
                if text.len() > MAX_IMAGE_TEXT_INPUT_BYTES {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                String::new()
            }
        };
        if !self.user_enabled && !self.bg_feature {
            return Err(Error::NotFound {
                what: "image_text_request",
            });
        }
        match self.take_matching_in_flight(request_id) {
            Some(FinishMatch::User { finished, next }) => {
                let _ = std::fs::remove_file(&finished.path);
                if finished.purpose == ImageTextPurpose::ScreenArea {
                    lock(&self.state).cleaning_screen_area = false;
                }
                let action = if status == ImageTextStatus::NotRead || normalized.is_empty() {
                    Action::ShowMessage(EMPTY_IMAGE_TEXT_MESSAGE.to_owned())
                } else {
                    Action::CopyText(normalized)
                };
                if let Some(next_req) = next {
                    self.search.post(Notice::ImageTextWanted(next_req));
                }
                Ok(action)
            }
            Some(FinishMatch::Bg {
                finished,
                should_store,
                next,
            }) => {
                if should_store {
                    match finished.target {
                        BgTarget::Clip { hash } => {
                            if let Some(cb) = self.on_clip_answer.get() {
                                cb(hash, status, normalized);
                            }
                        }
                        BgTarget::Screenshot {
                            size_bytes,
                            created_ms,
                        } => {
                            if let Some(cb) = self.on_screenshot_answer.get() {
                                cb(ScreenshotAnswer {
                                    generation: finished.generation,
                                    path: finished.path.to_string_lossy().into_owned(),
                                    size_bytes,
                                    created_ms,
                                    status,
                                    text: normalized,
                                });
                            }
                        }
                    }
                }
                if let Some(next_req) = next {
                    self.search.post(Notice::ImageTextWanted(next_req));
                }
                Ok(Action::None)
            }
            None => Err(Error::NotFound {
                what: "image_text_request",
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_trims_drops_empty_lines_and_cuts_at_64_kib() {
        let mixed = "  first line \t\r\n\r   \n\r\n\tsecond line  \rthird\r\n\n";
        assert_eq!(
            normalize_image_text(mixed).unwrap(),
            "first line\nsecond line\nthird"
        );
        assert_eq!(normalize_image_text("  \r\n \t \r ").unwrap(), "");

        // Construct input whose normalized form places a 4-byte emoji across the 64 KiB limit.
        let mut long = "a".repeat(MAX_IMAGE_TEXT_BYTES - 2);
        long.push('😀');
        long.push_str("\ntail");
        let cut = normalize_image_text(&long).unwrap();
        assert_eq!(cut.len(), MAX_IMAGE_TEXT_BYTES - 2);
        assert!(std::str::from_utf8(cut.as_bytes()).is_ok());

        let exact_boundary = "é".repeat(MAX_IMAGE_TEXT_BYTES / 2);
        let cut_exact = normalize_image_text(&exact_boundary).unwrap();
        assert_eq!(cut_exact.len(), MAX_IMAGE_TEXT_BYTES);

        // Separator newline right before a multi-byte char that cannot fit must be stripped too.
        let mut sep_edge = "a".repeat(MAX_IMAGE_TEXT_BYTES - 2);
        sep_edge.push_str("\n😀");
        let cut_sep = normalize_image_text(&sep_edge).unwrap();
        assert_eq!(cut_sep.len(), MAX_IMAGE_TEXT_BYTES - 2);
        assert!(!cut_sep.ends_with('\n'));

        // Oversized single line does not reallocate past MAX_IMAGE_TEXT_BYTES.
        let huge_line = "b".repeat(MAX_IMAGE_TEXT_INPUT_BYTES);
        let cut_huge = normalize_image_text(&huge_line).unwrap();
        assert_eq!(cut_huge.len(), MAX_IMAGE_TEXT_BYTES);
        assert_eq!(cut_huge.capacity(), MAX_IMAGE_TEXT_BYTES);

        let too_long = "x".repeat(MAX_IMAGE_TEXT_INPUT_BYTES + 1);
        assert_eq!(
            normalize_image_text(&too_long).unwrap_err().kind(),
            crate::error::ErrorKind::InvalidArgument
        );
    }

    #[test]
    fn has_active_screen_area_tracks_in_flight_and_queued() {
        let search = Shared::new();
        let lane = ImageTextLane::new(search, true, false);
        assert!(!lane.has_active_screen_area());

        let first = lane
            .enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/1.png"))
            .unwrap();
        assert!(lane.has_active_screen_area());

        let second = lane
            .enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/2.png"))
            .unwrap();
        assert!(lane.has_active_screen_area());

        lane.finish(first, ImageTextStatus::NotRead, "").unwrap();
        assert!(lane.has_active_screen_area());

        lane.finish(second, ImageTextStatus::NotRead, "").unwrap();
        assert!(!lane.has_active_screen_area());
    }

    #[test]
    fn no_request_without_the_bit() {
        let search = Shared::new();
        let lane = ImageTextLane::new(search, false, false);
        assert_eq!(
            lane.enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/x.png")),
            None
        );
        lane.set_background_enabled(true);
        assert_eq!(
            lane.enqueue_clip([1; 32], PathBuf::from("/tmp/c.png")),
            None
        );
        let err = lane
            .finish(1, ImageTextStatus::Read, "hi")
            .expect_err("disabled lane returns NotFound");
        assert_eq!(err.kind(), crate::error::ErrorKind::NotFound);
    }

    #[test]
    fn request_ids_are_never_reused() {
        let search = Shared::new();
        let lane = ImageTextLane::new(search, true, true);
        lane.set_background_enabled(true);
        let a = lane
            .enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/1.png"))
            .unwrap();
        let b = lane
            .enqueue_clip([2; 32], PathBuf::from("/tmp/2.png"))
            .unwrap();
        lane.finish(a, ImageTextStatus::NotRead, "").unwrap();
        let c = lane
            .enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/3.png"))
            .unwrap();
        assert!(a < b && b < c);
    }

    #[test]
    fn an_answered_id_is_not_found() {
        let search = Shared::new();
        let lane = ImageTextLane::new(search, true, false);
        let id = lane
            .enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/1.png"))
            .unwrap();
        assert_eq!(
            lane.finish(0, ImageTextStatus::Read, "a")
                .unwrap_err()
                .kind(),
            crate::error::ErrorKind::NotFound
        );
        assert_eq!(
            lane.finish(id, ImageTextStatus::Read, "a").unwrap(),
            Action::CopyText("a".to_owned())
        );
        assert_eq!(
            lane.finish(id, ImageTextStatus::Read, "a")
                .unwrap_err()
                .kind(),
            crate::error::ErrorKind::NotFound
        );
    }

    #[test]
    fn two_lanes_post_independently_and_clip_runs_before_screenshot() {
        let search = Shared::new();
        let lane = ImageTextLane::new(Arc::clone(&search), true, true);
        lane.set_background_enabled(true);

        // Start a background screenshot request (posted immediately).
        lane.enqueue_screenshots(vec![
            (PathBuf::from("/tmp/s1.png"), 10, 100),
            (PathBuf::from("/tmp/s2.png"), 20, 90),
        ]);
        // Queue a clip while s1 is in flight: clip must run before s2.
        let clip_id = lane
            .enqueue_clip([9; 32], PathBuf::from("/tmp/c1.png"))
            .unwrap();
        // Start a user ScreenArea request while s1 is in flight: posts immediately on user lane.
        let user_id = lane
            .enqueue(ImageTextPurpose::ScreenArea, PathBuf::from("/tmp/u1.png"))
            .unwrap();

        let (shot_id, shot_purpose, shot_level) = match search.take_notices().as_slice() {
            [Notice::ImageTextWanted(bg), Notice::ImageTextWanted(usr)] => {
                assert_eq!(usr.request_id, user_id);
                assert_eq!(usr.purpose, ImageTextPurpose::ScreenArea);
                assert_eq!(usr.level, ImageTextLevel::Accurate);
                (bg.request_id, bg.purpose, bg.level)
            }
            other => panic!("expected 2 independent lane notices, got {other:?}"),
        };
        assert_eq!(shot_purpose, ImageTextPurpose::Screenshot);
        assert_eq!(shot_level, ImageTextLevel::Fast);

        // Answering the first screenshot must post the queued clip before the second screenshot.
        assert_eq!(
            lane.finish(shot_id, ImageTextStatus::Read, "hello")
                .unwrap(),
            Action::None
        );
        let notices = search.take_notices();
        assert_eq!(notices.len(), 1);
        match &notices[0] {
            Notice::ImageTextWanted(req) => {
                assert_eq!(req.request_id, clip_id);
                assert_eq!(req.purpose, ImageTextPurpose::Clip);
                assert_eq!(req.level, ImageTextLevel::Fast);
            }
            other => panic!("expected clip next, got {other:?}"),
        }

        // Answering clip posts s2 next.
        assert_eq!(
            lane.finish(clip_id, ImageTextStatus::Read, "clip").unwrap(),
            Action::None
        );
        let notices = search.take_notices();
        assert_eq!(notices.len(), 1);
        match &notices[0] {
            Notice::ImageTextWanted(req) => {
                assert_eq!(req.purpose, ImageTextPurpose::Screenshot);
                assert_eq!(req.path, "/tmp/s2.png");
            }
            other => panic!("expected s2 next, got {other:?}"),
        }
    }

    #[test]
    fn stale_in_flight_generation_does_not_deduplicate_after_reenable() {
        let search = Shared::new();
        let lane = ImageTextLane::new(Arc::clone(&search), false, true);
        let clip_answers = Arc::new(Mutex::new(Vec::new()));
        let shot_answers = Arc::new(Mutex::new(Vec::new()));
        let clip_log = Arc::clone(&clip_answers);
        let shot_log = Arc::clone(&shot_answers);
        lane.set_clip_answer_handler(Arc::new(move |hash, status, text| {
            lock(&clip_log).push((hash, status, text));
        }));
        lane.set_screenshot_answer_handler(Arc::new(move |answer| {
            lock(&shot_log).push((answer.path, answer.status, answer.text));
        }));

        // 1) Clip: enqueue while on -> toggle off (bumps generation) -> toggle on -> re-enqueue.
        lane.set_background_enabled(true);
        let hash = [7_u8; 32];
        let stale_clip_id = lane
            .enqueue_clip(hash, PathBuf::from("/tmp/c1.png"))
            .unwrap();
        assert_eq!(search.take_notices().len(), 1);

        lane.set_background_enabled(false);
        lane.set_background_enabled(true);

        let fresh_clip_id = lane
            .enqueue_clip(hash, PathBuf::from("/tmp/c1.png"))
            .expect("stale in-flight clip generation must not deduplicate re-enqueue");
        assert_ne!(fresh_clip_id, stale_clip_id);
        assert!(
            search.take_notices().is_empty(),
            "stale request still in flight"
        );

        // Finishing stale request drops its answer and posts the queued fresh request.
        lane.finish(stale_clip_id, ImageTextStatus::Read, "stale clip")
            .unwrap();
        assert!(lock(&clip_answers).is_empty());
        let notices = search.take_notices();
        assert_eq!(notices.len(), 1);
        match &notices[0] {
            Notice::ImageTextWanted(req) => assert_eq!(req.request_id, fresh_clip_id),
            other => panic!("expected fresh clip notice, got {other:?}"),
        }

        lane.finish(fresh_clip_id, ImageTextStatus::Read, "fresh clip")
            .unwrap();
        assert_eq!(
            *lock(&clip_answers),
            vec![(hash, ImageTextStatus::Read, "fresh clip".to_owned())]
        );

        // 2) Screenshot: enqueue while on -> toggle off -> toggle on -> re-enqueue same path.
        let shot_path = PathBuf::from("/tmp/s1.png");
        lane.enqueue_screenshots(vec![(shot_path.clone(), 100, 200)]);
        let stale_shot_id = match search.take_notices().as_slice() {
            [Notice::ImageTextWanted(req)] => req.request_id,
            other => panic!("expected initial screenshot notice, got {other:?}"),
        };

        lane.set_background_enabled(false);
        lane.set_background_enabled(true);
        lane.enqueue_screenshots(vec![(shot_path.clone(), 100, 200)]);
        assert!(
            search.take_notices().is_empty(),
            "stale screenshot still in flight"
        );

        lane.finish(stale_shot_id, ImageTextStatus::Read, "stale shot")
            .unwrap();
        assert!(lock(&shot_answers).is_empty());
        let fresh_shot_id = match search.take_notices().as_slice() {
            [Notice::ImageTextWanted(req)] => {
                assert_eq!(req.path, "/tmp/s1.png");
                req.request_id
            }
            other => panic!("expected fresh screenshot notice, got {other:?}"),
        };

        lane.finish(fresh_shot_id, ImageTextStatus::Read, "fresh shot")
            .unwrap();
        assert_eq!(
            *lock(&shot_answers),
            vec![(
                "/tmp/s1.png".to_owned(),
                ImageTextStatus::Read,
                "fresh shot".to_owned()
            )]
        );
    }
}
