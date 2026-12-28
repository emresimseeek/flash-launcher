//! Built-in screenshots plugin (`Scope::Screenshots`) and latest-screenshot resolver.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwap;
use flash_plugin_capabilities::sniff::{
    ImageCheckError, ImageFormats, ImageKind, check_image_file_with,
};
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};
use flash_store::{IMAGE_TEXT_NOT_READ, IMAGE_TEXT_READ, LazyReader};

use crate::abi::{ImageTextStatus, MAX_WINDOW, Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::clock::{CoreClock, age_of};
use crate::error::Error;
use crate::fts::build_query;
use crate::image_text::{ImageTextLane, ScreenshotAnswer};
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_TERTIARY, RowAction,
    RowActionKind, RowPlace, SHORTCUT_MOD_ALT, SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey,
    shortcuts_of, shortcuts_of_actions,
};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};
use crate::sync::lock;
use crate::writer::{ScreenshotTextJob, WriterHandle};

/// Maximum records accepted in one screenshots feed: caps one snapshot on a Desktop with years
/// of screenshots; the app keeps the newest and counts the rest.
pub const MAX_SCREENSHOTS: usize = 5_000;
/// Maximum recent candidates inspected when resolving the latest screenshot: a folder may hold a
/// few files named like images that fail signature checks, and eight stats/reads stay under 1 ms.
pub const MAX_LATEST_TRIES: usize = 8;
/// Maximum file size accepted for a screenshot row or latest pick (64 MiB): high-DPI HDR captures
/// can pass plugin-row 16 MiB while reads still run once off the UI thread.
pub const MAX_SCREENSHOT_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum configured folders in `[screenshots] folders`: bounds one scope entry's reads.
pub const MAX_SCREENSHOT_FOLDERS: usize = 8;
/// Maximum UTF-8 byte length of a screenshot path or configured folder entry.
pub const MAX_SCREENSHOT_PATH_BYTES: usize = 4_096;

const MAX_BROWSE_HITS: usize = MAX_WINDOW as usize;
const CHECK_EVERY_ROWS: u64 = 256;

#[derive(Default)]
struct ScreenshotDiskState {
    reader: LazyReader,
    query: String,
}

#[derive(Default)]
struct ScreenshotDisk {
    state: Mutex<ScreenshotDiskState>,
}

impl std::fmt::Debug for ScreenshotDisk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenshotDisk").finish()
    }
}

impl ScreenshotDisk {
    fn attach(&self, db_dir: PathBuf) {
        lock(&self.state).reader = LazyReader::new(db_dir);
    }

    fn detach(&self) {
        lock(&self.state).reader.close();
    }

    #[cfg(test)]
    fn is_reader_open(&self) -> bool {
        lock(&self.state).reader.is_open()
    }
}

/// Section `[screenshots]` schema for `config.toml`.
pub static SCREENSHOTS_SCHEMA: Schema = Schema {
    section: "screenshots",
    settings: &[SettingDescriptor {
        key: "folders",
        kind: SettingKind::StringList,
        default: "[]",
        doc: "Folders searched for screenshots, as absolute paths (\"~\" is your home folder). Empty means the folder your screenshot settings save to.",
        check: Some(check_folders),
        sync: SyncRule::Never,
    }],
    check: None,
};

fn check_folders(value: &Value) -> Result<(), &'static str> {
    let entries = value.as_array().unwrap_or(&[]);
    if entries.len() > MAX_SCREENSHOT_FOLDERS {
        return Err("more than 8 screenshot folders");
    }
    let mut seen = HashSet::with_capacity(entries.len());
    for raw in entries {
        let folder = raw.as_str().unwrap_or_default();
        if folder.is_empty() || folder.len() > MAX_SCREENSHOT_PATH_BYTES {
            return Err("a folder is empty or longer than 4096 bytes");
        }
        if folder.contains(['\0', '\n']) {
            return Err("a folder holds a control character");
        }
        let home = folder == "~"
            || folder.starts_with("~/")
            || (cfg!(windows) && folder.starts_with("~\\"));
        if !home && !Path::new(folder).is_absolute() {
            return Err("a folder is neither ~ nor an absolute path");
        }
        if !seen.insert(crate::plugins::files::trim_end_separators(folder)) {
            return Err("a folder is listed twice");
        }
    }
    Ok(())
}

/// One screenshot record supplied by the app for `Scope::Screenshots` or latest resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenshotInput<'a> {
    /// File creation timestamp in Unix milliseconds (`0..=i64::MAX`).
    pub created_ms: i64,
    /// File size in bytes when read by the app.
    pub size_bytes: u64,
    /// Absolute UTF-8 path on this OS without NUL or LF.
    pub path: &'a str,
}

#[derive(Debug, Clone)]
struct ScreenshotEntry {
    path: Arc<str>,
    title: String,
    created_ms: i64,
    has_text: bool,
}

/// Read-only snapshot of the screenshots scope currently in RAM.
#[derive(Debug)]
pub struct ScreenshotsView {
    entries: Vec<ScreenshotEntry>,
    keys: KeySet,
    by_path: HashMap<Arc<str>, usize>,
    clock: Arc<CoreClock>,
    disk: Arc<ScreenshotDisk>,
    text_search_enabled: bool,
}

impl ScreenshotsView {
    fn empty(clock: Arc<CoreClock>, disk: Arc<ScreenshotDisk>) -> Self {
        Self {
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            by_path: HashMap::new(),
            clock,
            disk,
            text_search_enabled: false,
        }
    }

    fn from_sorted(
        sorted: Vec<ScreenshotInput<'_>>,
        has_text_flags: &[bool],
        clock: Arc<CoreClock>,
        disk: Arc<ScreenshotDisk>,
        text_search_enabled: bool,
    ) -> Self {
        let mut entries = Vec::with_capacity(sorted.len());
        let mut builder = KeySet::builder();
        let mut by_path = HashMap::with_capacity(sorted.len());
        for (idx, item) in sorted.into_iter().enumerate() {
            let path: Arc<str> = Arc::from(item.path);
            let title = display_title(item.path);
            builder.push_item(&title, &[]);
            by_path.insert(Arc::clone(&path), idx);
            entries.push(ScreenshotEntry {
                path,
                title,
                created_ms: item.created_ms,
                has_text: has_text_flags.get(idx).copied().unwrap_or(false),
            });
        }
        Self {
            entries,
            keys: builder.build(),
            by_path,
            clock,
            disk,
            text_search_enabled,
        }
    }

    fn with_text_flag(&self, path: &str, has_text: bool) -> Option<Self> {
        let &idx = self.by_path.get(path)?;
        if self.entries.get(idx)?.has_text == has_text {
            return None;
        }
        let mut entries = self.entries.clone();
        entries[idx].has_text = has_text;
        let mut builder = KeySet::builder();
        for entry in &entries {
            builder.push_item(&entry.title, &[]);
        }
        Some(Self {
            entries,
            keys: builder.build(),
            by_path: self.by_path.clone(),
            clock: Arc::clone(&self.clock),
            disk: Arc::clone(&self.disk),
            text_search_enabled: self.text_search_enabled,
        })
    }

    fn without_text_flags(&self, text_search_enabled: bool) -> Self {
        let mut entries = self.entries.clone();
        for entry in &mut entries {
            entry.has_text = false;
        }
        let mut builder = KeySet::builder();
        for entry in &entries {
            builder.push_item(&entry.title, &[]);
        }
        Self {
            entries,
            keys: builder.build(),
            by_path: self.by_path.clone(),
            clock: Arc::clone(&self.clock),
            disk: Arc::clone(&self.disk),
            text_search_enabled,
        }
    }

    /// Builds a read-only screenshot snapshot directly from records (used by allocation checks).
    pub fn view_for_records(
        records: &[ScreenshotInput<'_>],
        clock: Arc<CoreClock>,
    ) -> Result<Self, Error> {
        let sorted = validate_and_sort(records)?;
        Ok(Self::from_sorted(
            sorted,
            &[],
            clock,
            Arc::new(ScreenshotDisk::default()),
            false,
        ))
    }

    /// Searches keys using the shared name matcher without allocating per item.
    pub fn search_loaded<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let total = self.entries.len();
            for idx in 0..total.min(MAX_BROWSE_HITS) {
                let Ok(slot) = u32::try_from(idx) else {
                    break;
                };
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "MAX_SCREENSHOTS is 5000, exact in f64"
                )]
                let recency = (total - idx) as f64;
                out.push(Hit {
                    plugin: PluginId::SCREENSHOTS,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX,
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: recency,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::SCREENSHOTS, q, out);
    }
}

impl PluginView for ScreenshotsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        self.search_loaded(q, out);
    }

    fn search_slow<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() || !self.text_search_enabled || self.entries.is_empty() {
            return;
        }
        if !out.accepts(Tier::Substring) {
            return;
        }
        let mut guard = lock(&self.disk.state);
        let state = &mut *guard;
        if !build_query(q.folded, &mut state.query) {
            return;
        }
        let Some(reader) = state.reader.get_or_open().ok().flatten() else {
            return;
        };
        let total = self.entries.len();
        let mut rows = 0_u64;
        let _ = reader.screenshot_fts_each(&state.query, |_, path| {
            rows += 1;
            if rows.is_multiple_of(CHECK_EVERY_ROWS) && out.cancelled() {
                return false;
            }
            if let Some(&idx) = self.by_path.get(path)
                && let Ok(slot) = u32::try_from(idx)
            {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "MAX_SCREENSHOTS is 5000, exact in f64"
                )]
                let recency = (total - idx) as f64;
                out.push(Hit {
                    plugin: PluginId::SCREENSHOTS,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Substring,
                    score: 0,
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: recency,
                    exactness: 0,
                });
            }
            true
        });
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        scratch.subtitle.clear();
        age_of(self.clock.now_ms(), entry.created_ms, &mut scratch.subtitle);
        Some(Row {
            kind: RecordKind::Screenshot,
            title: &entry.title,
            subtitle: &scratch.subtitle,
            icon_key: &entry.path,
            accessory: "",
            stable_id: &entry.path,
            title_is_key: true,
            arg: "",
        })
    }
}

fn display_title(path: &str) -> String {
    let p = Path::new(path);
    p.file_stem()
        .or_else(|| p.file_name())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn validate_and_sort<'a>(
    records: &[ScreenshotInput<'a>],
) -> Result<Vec<ScreenshotInput<'a>>, Error> {
    if records.len() > MAX_SCREENSHOTS {
        return Err(Error::InvalidArgument { what: "records" });
    }
    let mut seen = HashSet::with_capacity(records.len());
    for rec in records {
        if rec.created_ms < 0 {
            return Err(Error::InvalidArgument {
                what: "record.created_ms",
            });
        }
        if rec.path.is_empty()
            || rec.path.len() > MAX_SCREENSHOT_PATH_BYTES
            || rec.path.contains(['\0', '\n'])
            || !Path::new(rec.path).is_absolute()
        {
            return Err(Error::InvalidArgument {
                what: "record.path",
            });
        }
        if !seen.insert(rec.path) {
            return Err(Error::InvalidArgument {
                what: "record.path",
            });
        }
    }
    let mut sorted = records.to_vec();
    sorted.sort_unstable_by(|a, b| {
        b.created_ms
            .cmp(&a.created_ms)
            .then_with(|| a.path.as_bytes().cmp(b.path.as_bytes()))
    });
    Ok(sorted)
}

fn format_image_arg(kind: ImageKind, path: &str) -> String {
    format!("{}\n{path}", kind.as_str())
}

fn inspect_screenshot(path: &str) -> Result<ImageKind, Error> {
    match check_image_file_with(
        Path::new(path),
        ImageFormats::ALL,
        MAX_SCREENSHOT_BYTES,
        false,
    ) {
        Ok(kind) => Ok(kind),
        Err(ImageCheckError::NotFound) => Err(Error::NotFound { what: "screenshot" }),
        Err(ImageCheckError::Invalid) => Err(Error::InvalidArgument { what: "screenshot" }),
    }
}

/// Validates `records` without storing them and returns `PASTE_IMAGE` or `COPY_IMAGE` for the
/// newest valid image among at most [`MAX_LATEST_TRIES`] candidates.
pub fn resolve_latest(records: &[ScreenshotInput<'_>], arg: &str) -> Result<Action, Error> {
    let paste = match arg {
        "paste" => true,
        "copy" => false,
        _ => return Err(Error::InvalidArgument { what: "arg" }),
    };
    let sorted = validate_and_sort(records)?;
    for rec in sorted.into_iter().take(MAX_LATEST_TRIES) {
        if let Ok(kind) = check_image_file_with(
            Path::new(rec.path),
            ImageFormats::ALL,
            MAX_SCREENSHOT_BYTES,
            false,
        ) {
            let action_arg = format_image_arg(kind, rec.path);
            return Ok(if paste {
                Action::PasteImage(action_arg)
            } else {
                Action::CopyImage(action_arg)
            });
        }
    }
    Err(Error::NotFound { what: "screenshot" })
}

const PASTE_PRIMARY: RowAction = RowAction::activate(Pick::Primary, ENTER, "Paste", "Paste")
    .names_front_app("Paste to {app}", "Paste to {app}");
const COPY_ALTERNATE: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Copy Screenshot",
    "Copy Screenshot",
);
const QUICK_LOOK: RowAction = RowAction::other(
    RowActionKind::QuickLook,
    Some(Shortcut::primary(ShortcutKey::Letter(b'Y'), 0)),
    "Quick Look",
);
const COPY_PATH: RowAction = RowAction::other(
    RowActionKind::CopyPath,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy Path",
);
const SHARE: RowAction = RowAction::other(RowActionKind::Share, None, "Share\u{2026}");
pub(crate) const COPY_IMAGE_TEXT: RowAction = RowAction::activate(
    Pick::ImageText,
    Shortcut::primary(ShortcutKey::Letter(b'T'), SHORTCUT_MOD_SHIFT),
    "Copy Text",
    "",
);

#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(
        dead_code,
        reason = "the macOS screenshots list is read on macOS and by the cross-OS table tests"
    )
)]
pub(crate) const MAC_ACTIONS: [ActionSpec; 7] = [
    ActionSpec::Fixed(PASTE_PRIMARY),
    ActionSpec::Fixed(COPY_ALTERNATE),
    ActionSpec::Fixed(QUICK_LOOK),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::OpenWith,
            Some(Shortcut::primary(
                ShortcutKey::Letter(b'O'),
                SHORTCUT_MOD_ALT,
            )),
            "Open With\u{2026}",
        )
        .with_flag(ROW_ACTION_FLAG_TERTIARY),
    ),
    ActionSpec::Fixed(COPY_PATH),
    ActionSpec::Fixed(SHARE),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::MoveToTrash,
        None,
        "Move to Trash",
    )),
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows screenshots list is read on Windows and by the cross-OS table tests"
    )
)]
pub(crate) const WINDOWS_ACTIONS: [ActionSpec; 7] = [
    ActionSpec::Fixed(PASTE_PRIMARY),
    ActionSpec::Fixed(COPY_ALTERNATE),
    ActionSpec::Fixed(QUICK_LOOK),
    ActionSpec::Fixed(
        RowAction::other(RowActionKind::OpenWith, None, "Open With\u{2026}")
            .with_flag(ROW_ACTION_FLAG_TERTIARY),
    ),
    ActionSpec::Fixed(COPY_PATH),
    ActionSpec::Fixed(SHARE),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::MoveToTrash,
        None,
        "Move to Recycle Bin",
    )),
];

#[cfg(target_os = "linux")]
// Share is omitted on Linux: there is no standard cross-compositor desktop share sheet.
pub(crate) const LINUX_ACTIONS: [ActionSpec; 6] = [
    ActionSpec::Fixed(PASTE_PRIMARY),
    ActionSpec::Fixed(COPY_ALTERNATE),
    ActionSpec::Fixed(QUICK_LOOK),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::OpenWith,
            Some(Shortcut::primary(
                ShortcutKey::Letter(b'O'),
                SHORTCUT_MOD_ALT,
            )),
            "Open With\u{2026}",
        )
        .with_flag(ROW_ACTION_FLAG_TERTIARY),
    ),
    ActionSpec::Fixed(COPY_PATH),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::MoveToTrash,
        None,
        "Move to Trash",
    )),
];

#[cfg(target_os = "macos")]
const ACTIONS: &[ActionSpec] = &MAC_ACTIONS;
#[cfg(target_os = "linux")]
const ACTIONS: &[ActionSpec] = &LINUX_ACTIONS;
#[cfg(target_os = "windows")]
const ACTIONS: &[ActionSpec] = &WINDOWS_ACTIONS;

/// Built-in screenshots plugin (`PluginId::SCREENSHOTS`, `Scope::Screenshots`).
pub struct ScreenshotsPlugin {
    clock: Arc<CoreClock>,
    shared: Arc<Shared>,
    view: ArcSwap<ScreenshotsView>,
    // Serializes writes to `view` (matching `ClipboardPlugin::lock`); never held across disk waits.
    view_lock: Mutex<()>,
    clear_seq: AtomicU64,
    answer_seq: AtomicU64,
    disk: Arc<ScreenshotDisk>,
    app_reader: Mutex<LazyReader>,
    writer: OnceLock<WriterHandle>,
    image_text: OnceLock<Arc<ImageTextLane>>,
    text_in_images_feature: bool,
    text_in_images_enabled: AtomicBool,
}

impl ScreenshotsPlugin {
    /// Creates the screenshots plugin with an empty view; holds no paths until fed.
    #[must_use]
    pub(crate) fn new(
        clock: Arc<CoreClock>,
        shared: Arc<Shared>,
        text_in_images_feature: bool,
    ) -> Self {
        let disk = Arc::new(ScreenshotDisk::default());
        let view = ArcSwap::from_pointee(ScreenshotsView::empty(
            Arc::clone(&clock),
            Arc::clone(&disk),
        ));
        Self {
            clock,
            shared,
            view,
            view_lock: Mutex::new(()),
            clear_seq: AtomicU64::new(0),
            answer_seq: AtomicU64::new(0),
            disk,
            app_reader: Mutex::new(LazyReader::default()),
            writer: OnceLock::new(),
            image_text: OnceLock::new(),
            text_in_images_feature,
            text_in_images_enabled: AtomicBool::new(false),
        }
    }

    /// Attaches lazy SQLite reader slots, writer, and the background OCR lane during core startup.
    pub(crate) fn attach_text_store(
        &self,
        db_dir: PathBuf,
        writer: WriterHandle,
        image_text: Arc<ImageTextLane>,
    ) {
        self.disk.attach(db_dir.clone());
        *lock(&self.app_reader) = LazyReader::new(db_dir);
        let _ = self.writer.set(writer);
        let _ = self.image_text.set(image_text);
    }

    /// Closes both readers during core shutdown before the writer stops.
    pub(crate) fn detach_readers(&self) {
        self.disk.detach();
        lock(&self.app_reader).close();
    }

    #[cfg(test)]
    pub(crate) fn any_reader_open(&self) -> bool {
        self.disk.is_reader_open() || lock(&self.app_reader).is_open()
    }

    /// Updates whether background screenshot OCR and FTS search are enabled.
    pub(crate) fn set_text_in_images_enabled(&self, enabled: bool) {
        let active = self.text_in_images_feature && enabled;
        let _guard = lock(&self.view_lock);
        self.text_in_images_enabled.store(active, Ordering::Release);
        if !active {
            let current = self.view.load_full();
            self.view.store(Arc::new(current.without_text_flags(false)));
        }
    }

    fn is_answer_current(&self, lane_generation: u64) -> bool {
        self.text_in_images_enabled.load(Ordering::Acquire)
            && self
                .image_text
                .get()
                .is_none_or(|lane| lane.is_background_generation(lane_generation))
    }

    /// Stores one background OCR answer for a screenshot file and refreshes the open scope.
    pub(crate) fn apply_image_text_answer(&self, answer: ScreenshotAnswer) {
        let Some(writer) = self.writer.get() else {
            return;
        };
        let writer_gen = {
            let _guard = lock(&self.view_lock);
            if !self.is_answer_current(answer.generation) {
                return;
            }
            writer.image_text_generation()
        };
        let state = match answer.status {
            ImageTextStatus::Read => IMAGE_TEXT_READ,
            ImageTextStatus::NotRead => IMAGE_TEXT_NOT_READ,
        };
        let Ok(has_text) = writer.save_screenshot_text(ScreenshotTextJob {
            path: answer.path.clone(),
            size_bytes: answer.size_bytes,
            created_ms: answer.created_ms,
            state,
            text: answer.text,
            generation: writer_gen,
        }) else {
            return;
        };
        let _guard = lock(&self.view_lock);
        if !self.is_answer_current(answer.generation)
            || writer.image_text_generation() != writer_gen
        {
            return;
        }
        self.answer_seq.fetch_add(1, Ordering::AcqRel);
        if has_text {
            let current = self.view.load_full();
            if let Some(next) = current.with_text_flag(&answer.path, true) {
                self.view.store(Arc::new(next));
                self.shared.mark_stale();
            } else if !current.entries.is_empty() {
                self.shared.mark_stale();
            }
        }
    }

    fn sync_stored_texts(
        &self,
        sorted: &[ScreenshotInput<'_>],
    ) -> (Vec<bool>, Vec<(PathBuf, u64, i64)>) {
        let mut has_text_flags = vec![false; sorted.len()];
        let mut to_queue: Vec<(PathBuf, u64, i64)> = Vec::new();
        let paths: Vec<&str> = sorted.iter().map(|r| r.path).collect();
        let stored = {
            let mut reader = lock(&self.app_reader);
            reader
                .get_or_open()
                .ok()
                .flatten()
                .and_then(|r| r.screenshot_text_metas(&paths).ok())
                .unwrap_or_default()
        };
        let mut stale_paths = Vec::new();
        let mut keep_paths = HashSet::with_capacity(sorted.len());
        for (idx, rec) in sorted.iter().enumerate() {
            keep_paths.insert(rec.path.to_owned());
            if let Some(meta) = stored.get(rec.path) {
                if meta.size_bytes == rec.size_bytes && meta.created_ms == rec.created_ms {
                    has_text_flags[idx] = meta.has_text;
                } else {
                    stale_paths.push(rec.path.to_owned());
                    to_queue.push((PathBuf::from(rec.path), rec.size_bytes, rec.created_ms));
                }
            } else {
                to_queue.push((PathBuf::from(rec.path), rec.size_bytes, rec.created_ms));
            }
        }
        if let Some(writer) = self.writer.get() {
            let min_created_ms = sorted.last().map_or(0, |r| r.created_ms);
            let _ = writer.sync_screenshot_texts(stale_paths, min_created_ms, keep_paths);
        }
        (has_text_flags, to_queue)
    }

    /// Replaces the RAM view with `records`; an empty slice clears without posting stale.
    pub(crate) fn set(&self, records: &[ScreenshotInput<'_>]) -> Result<(), Error> {
        let sorted = validate_and_sort(records)?;
        if sorted.is_empty() {
            self.clear_view();
            return Ok(());
        }
        loop {
            let start_clear = self.clear_seq.load(Ordering::Acquire);
            let start_answer = self.answer_seq.load(Ordering::Acquire);
            let start_writer_gen = self
                .writer
                .get()
                .map_or(0, WriterHandle::image_text_generation);
            let ocr_on_before = self.text_in_images_enabled.load(Ordering::Acquire);
            let (has_text_flags, to_queue) = if ocr_on_before {
                self.sync_stored_texts(&sorted)
            } else {
                (vec![false; sorted.len()], Vec::new())
            };
            let _guard = lock(&self.view_lock);
            if self.clear_seq.load(Ordering::Acquire) != start_clear {
                return Ok(());
            }
            let ocr_on = self.text_in_images_enabled.load(Ordering::Acquire);
            let writer_gen = self
                .writer
                .get()
                .map_or(0, WriterHandle::image_text_generation);
            if ocr_on != ocr_on_before
                || writer_gen != start_writer_gen
                || (ocr_on && self.answer_seq.load(Ordering::Acquire) != start_answer)
            {
                continue;
            }
            let next = Arc::new(ScreenshotsView::from_sorted(
                sorted,
                &has_text_flags,
                Arc::clone(&self.clock),
                Arc::clone(&self.disk),
                ocr_on,
            ));
            self.view.store(next);
            self.shared.mark_stale();
            if ocr_on
                && !to_queue.is_empty()
                && let Some(lane) = self.image_text.get()
            {
                lane.enqueue_screenshots(to_queue);
            }
            return Ok(());
        }
    }

    /// Clears all held paths from RAM without posting an event and drops waiting screenshot OCR
    /// requests.
    pub(crate) fn clear_view(&self) {
        let _guard = lock(&self.view_lock);
        self.clear_seq.fetch_add(1, Ordering::AcqRel);
        self.view.store(Arc::new(ScreenshotsView::empty(
            Arc::clone(&self.clock),
            Arc::clone(&self.disk),
        )));
        if self.text_in_images_enabled.load(Ordering::Acquire)
            && let Some(lane) = self.image_text.get()
        {
            lane.drop_waiting_screenshots();
        }
    }
}

impl Plugin for ScreenshotsPlugin {
    fn id(&self) -> u16 {
        PluginId::SCREENSHOTS
    }

    fn name(&self) -> &'static str {
        "screenshots"
    }

    fn speed(&self) -> Speed {
        if self.text_in_images_enabled.load(Ordering::Acquire) {
            Speed::FastThenSlow
        } else {
            Speed::Fast
        }
    }

    fn scope(&self) -> Scope {
        Scope::Screenshots
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&SCREENSHOTS_SCHEMA)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if pick == Pick::ImageText {
            if !self.text_in_images_feature {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let view = self.view.load();
            if !view.by_path.contains_key(stable_id) {
                return Err(Error::NotFound { what: "screenshot" });
            }
            let text = {
                let mut reader = lock(&self.app_reader);
                reader
                    .get_or_open()?
                    .ok_or(Error::ShuttingDown)?
                    .screenshot_text_by_path(stable_id)?
            };
            return match text {
                Some(text) => Ok(Action::CopyText(text)),
                None => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.view.load();
        if !view.by_path.contains_key(stable_id) {
            return Err(Error::NotFound { what: "screenshot" });
        }
        let kind = inspect_screenshot(stable_id)?;
        let arg = format_image_arg(kind, stable_id);
        Ok(match pick {
            Pick::Primary => Action::PasteImage(arg),
            Pick::Alternate => Action::CopyImage(arg),
            _ => unreachable!(),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend_for_os(ACTIONS);
        if self.text_in_images_feature {
            let view = self.view.load();
            if let Some(&idx) = view.by_path.get(stable_id)
                && view.entries.get(idx).is_some_and(|e| e.has_text)
            {
                out.push(COPY_IMAGE_TEXT);
            }
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
        if self.text_in_images_feature {
            shortcuts_of_actions(&[COPY_IMAGE_TEXT], out);
        }
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::Screenshots {
            self.clear_view();
        }
    }
}
