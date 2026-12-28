//! Fast Image Tools plugin (`Scope::ImageTools`, `PluginId::IMAGE_TOOLS`).
//!
//! Parses image resize, compress, format conversion, and background removal queries in pure Rust,
//! resolves target image files from explicit query paths, the active Finder/Explorer selection, or
//! the latest clipboard image, computes collision-safe deterministic output paths, and emits
//! structured `Action::RunProgram("image_tools:<json>")` jobs for the OS media bridge.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};
use serde::{Deserialize, Serialize};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::file_selection::FileSelectionPlugin;
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut, ShortcutKey};

const PRIMARY_ENTER: Shortcut = Shortcut::primary(ShortcutKey::Enter, 0);

const RUN_IMAGE_TOOL: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Run Image Tool", "Run Image Tool");
const COPY_OUTPUT_PATH: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Copy Output Path",
    "Copy Output Path",
);

/// Prefix used on `Action::RunProgram` payloads routed to the OS image processor.
pub const IMAGE_TOOLS_PROGRAM_PREFIX: &str = "image_tools:";

/// Supported image file extensions (lowercase, without leading dot).
pub const SUPPORTED_IMAGE_EXTENSIONS: &[&str] =
    &["png", "jpg", "jpeg", "webp", "heic", "tiff", "tif"];

/// Maximum target images accepted in one batch job.
pub const MAX_IMAGE_BATCH: usize = 64;
/// Minimum allowed pixel dimension for resize operations.
pub const MIN_RESIZE_PX: u32 = 16;
/// Maximum allowed pixel dimension for resize operations.
pub const MAX_RESIZE_PX: u32 = 16_384;
/// Minimum allowed percentage scale.
pub const MIN_RESIZE_PERCENT: u16 = 1;
/// Maximum allowed percentage scale.
pub const MAX_RESIZE_PERCENT: u16 = 400;

/// Supported target image formats for format conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    /// Portable Network Graphics (lossless, alpha).
    Png,
    /// JPEG (lossy).
    Jpg,
    /// WebP.
    Webp,
    /// High Efficiency Image Container.
    Heic,
    /// Tagged Image File Format.
    Tiff,
}

impl ImageFormat {
    /// Canonical file extension (without leading dot).
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Heic => "heic",
            Self::Tiff => "tiff",
        }
    }

    /// Display label used in row titles.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpg => "JPEG",
            Self::Webp => "WebP",
            Self::Heic => "HEIC",
            Self::Tiff => "TIFF",
        }
    }

    /// Parses a format token (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().trim_start_matches('.').to_ascii_lowercase();
        match lower.as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpg),
            "webp" => Some(Self::Webp),
            "heic" => Some(Self::Heic),
            "tiff" | "tif" => Some(Self::Tiff),
            _ => None,
        }
    }
}

/// Supported image processing operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageOp {
    /// Resize preserving aspect ratio so width fits within `width` pixels.
    ResizeWidth(u32),
    /// Resize preserving aspect ratio to fit inside `width x height` pixels.
    ResizeFit {
        /// Maximum output width in pixels.
        width: u32,
        /// Maximum output height in pixels.
        height: u32,
    },
    /// Scale dimensions by `percent` (1..=400).
    ResizePercent(u16),
    /// Re-encode with lossy quality `1..=100`.
    Compress(u8),
    /// Convert to target [`ImageFormat`].
    Convert(ImageFormat),
    /// Isolate foreground subject and write transparent PNG.
    RemoveBackground,
}

impl ImageOp {
    /// Human-readable operation title for `count` target images.
    #[must_use]
    pub fn title_for(self, count: usize) -> String {
        let target = if count == 1 {
            String::new()
        } else {
            format!(" ({count} images)")
        };
        match self {
            Self::ResizeWidth(w) => format!("Resize to {w}px wide{target}"),
            Self::ResizeFit { width, height } => format!("Resize to {width}x{height}{target}"),
            Self::ResizePercent(pct) => format!("Resize to {pct}%{target}"),
            Self::Compress(q) => format!("Compress ({q}% quality){target}"),
            Self::Convert(fmt) => format!("Convert to {}{target}", fmt.label()),
            Self::RemoveBackground => format!("Remove Background{target}"),
        }
    }

    /// Short right-hand accessory label.
    #[must_use]
    pub fn accessory(self) -> String {
        match self {
            Self::ResizeWidth(w) => format!("{w}px"),
            Self::ResizeFit { width, height } => format!("{width}x{height}"),
            Self::ResizePercent(pct) => format!("{pct}%"),
            Self::Compress(q) => format!("Q{q}"),
            Self::Convert(fmt) => fmt.label().to_owned(),
            Self::RemoveBackground => "PNG".to_owned(),
        }
    }

    fn suffix(self) -> String {
        match self {
            Self::ResizeWidth(w) => format!("_{w}w"),
            Self::ResizeFit { width, height } => format!("_{width}x{height}"),
            Self::ResizePercent(pct) => format!("_{pct}pct"),
            Self::Compress(q) => format!("_q{q}"),
            Self::Convert(_) => String::new(),
            Self::RemoveBackground => "_nobg".to_owned(),
        }
    }

    fn op_name(self) -> &'static str {
        match self {
            Self::ResizeWidth(_) | Self::ResizeFit { .. } | Self::ResizePercent(_) => "resize",
            Self::Compress(_) => "compress",
            Self::Convert(_) => "convert",
            Self::RemoveBackground => "remove_bg",
        }
    }
}

/// One input/output path pair serialized inside an [`ImageToolJob`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageToolItem {
    /// Absolute source image path.
    pub input: String,
    /// Deterministic non-colliding output path.
    pub output: String,
}

/// Structured job payload serialized after [`IMAGE_TOOLS_PROGRAM_PREFIX`] in `Action::RunProgram`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageToolJob {
    /// Operation discriminator: `"resize"`, `"compress"`, `"convert"`, or `"remove_bg"`.
    pub op: String,
    /// Optional target width in pixels (resize).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Optional target height in pixels (resize).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Optional percentage scale (resize).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u16>,
    /// Optional quality `1..=100` (compress).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<u8>,
    /// Optional output format extension (`convert` or `remove_bg`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Concrete input/output pairs to process.
    pub items: Vec<ImageToolItem>,
}

impl ImageToolJob {
    /// Builds a job for `op` and precomputed `items`.
    #[must_use]
    pub fn from_op(op: ImageOp, items: Vec<ImageToolItem>) -> Self {
        let (width, height, percent, quality, format) = match op {
            ImageOp::ResizeWidth(w) => (Some(w), None, None, None, None),
            ImageOp::ResizeFit { width, height } => (Some(width), Some(height), None, None, None),
            ImageOp::ResizePercent(p) => (None, None, Some(p), None, None),
            ImageOp::Compress(q) => (None, None, None, Some(q), None),
            ImageOp::Convert(fmt) => (None, None, None, None, Some(fmt.extension().to_owned())),
            ImageOp::RemoveBackground => (None, None, None, None, Some("png".to_owned())),
        };
        Self {
            op: op.op_name().to_owned(),
            width,
            height,
            percent,
            quality,
            format,
            items,
        }
    }

    /// Serializes this job into the `Action::RunProgram` payload string.
    #[must_use]
    pub fn to_program_key(&self) -> Option<String> {
        let json = serde_json::to_string(self).ok()?;
        Some(format!("{IMAGE_TOOLS_PROGRAM_PREFIX}{json}"))
    }
}

/// Parsed user query in `Scope::ImageTools`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedImageQuery {
    /// Explicit image file path extracted from the query, if any.
    pub explicit_path: Option<PathBuf>,
    /// Explicit parsed operation, if the user typed one.
    pub op: Option<ImageOp>,
    /// Lowercase filter words when no explicit command syntax matched.
    pub filter: String,
}

/// Returns `true` when `ext` (case-insensitive, with or without leading `.`) is a supported image
/// extension.
#[must_use]
pub fn is_supported_image_extension(ext: &str) -> bool {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_IMAGE_EXTENSIONS.contains(&lower.as_str())
}

/// Returns `true` when `path` has a supported image file extension and no parent-dir traversal.
#[must_use]
pub fn is_supported_image_path(path: &Path) -> bool {
    if has_traversal(path) {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_supported_image_extension)
}

fn has_traversal(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

/// Rejects protected OS directories so image outputs are never written into system folders.
#[must_use]
pub fn is_protected_dir(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let lower = raw.to_ascii_lowercase();
    lower == "/"
        || lower.starts_with("/system")
        || lower.starts_with("/usr")
        || lower.starts_with("/bin")
        || lower.starts_with("/sbin")
        || lower.starts_with("/library")
        || lower.starts_with("c:\\windows")
        || lower.starts_with("c:/windows")
}

/// Parses an image tool query such as `"resize 1200"`, `"resize 800x600"`, `"50%"`,
/// `"compress 80"`, `"to webp"`, `"remove background"`, optionally combined with a file path.
#[must_use]
pub fn parse_image_query(raw: &str, home: Option<&Path>) -> ParsedImageQuery {
    let tokens = split_tokens(raw);
    let mut explicit_path = None;
    let mut words: Vec<String> = Vec::new();

    for tok in tokens {
        if explicit_path.is_none()
            && let Some(path) = try_parse_image_path(&tok, home)
        {
            explicit_path = Some(path);
            continue;
        }
        words.push(tok.to_ascii_lowercase());
    }

    let op = parse_op_words(&words);
    let filter = if op.is_some() {
        String::new()
    } else {
        words.join(" ")
    };

    ParsedImageQuery {
        explicit_path,
        op,
        filter,
    }
}

fn split_tokens(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => {
                quote = None;
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            None if ch == '"' || ch == '\'' => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
                quote = Some(ch);
            }
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            Some(_) | None => current.push(ch),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn try_parse_image_path(token: &str, home: Option<&Path>) -> Option<PathBuf> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    let looks_like_path = trimmed.starts_with('/')
        || trimmed.starts_with("~/")
        || trimmed.starts_with("~\\")
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[0].is_ascii_alphabetic()
            && trimmed.as_bytes()[1] == b':'
            && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/'));
    if !looks_like_path {
        return None;
    }
    let expanded = if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        home?.join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    is_supported_image_path(&expanded).then_some(expanded)
}

fn parse_op_words(words: &[String]) -> Option<ImageOp> {
    if words.is_empty() {
        return None;
    }
    let first = words[0].as_str();
    let second = words.get(1).map(String::as_str);

    // "remove background", "remove bg", "rmbg", "nobg"
    if matches!(first, "rmbg" | "nobg" | "removebg") {
        return Some(ImageOp::RemoveBackground);
    }
    if first == "remove" && matches!(second, Some("bg" | "background")) {
        return Some(ImageOp::RemoveBackground);
    }

    // "to webp", "convert png"
    if matches!(first, "to" | "convert") {
        let fmt_tok = second
            .filter(|&s| s != "to")
            .or_else(|| words.get(2).map(String::as_str))?;
        return ImageFormat::parse(fmt_tok).map(ImageOp::Convert);
    }

    // "compress" or "compress 80"
    if first == "compress" {
        let quality = match second {
            None => 80,
            Some(raw_q) => {
                let num = raw_q.trim_end_matches('%').parse::<u8>().ok()?;
                if !(1..=100).contains(&num) {
                    return None;
                }
                num
            }
        };
        return Some(ImageOp::Compress(quality));
    }

    // "resize 1200", "resize 800x600", "resize 50%"
    if first == "resize" || first == "scale" {
        let spec = second?;
        return parse_resize_spec(spec);
    }

    // Bare shorthand: "50%" or "800x600"
    if words.len() == 1 && (first.ends_with('%') || first.contains('x')) {
        return parse_resize_spec(first);
    }

    None
}

fn parse_resize_spec(spec: &str) -> Option<ImageOp> {
    let trimmed = spec.trim();
    if let Some(pct_str) = trimmed.strip_suffix('%') {
        let pct = pct_str.parse::<u16>().ok()?;
        if (MIN_RESIZE_PERCENT..=MAX_RESIZE_PERCENT).contains(&pct) {
            return Some(ImageOp::ResizePercent(pct));
        }
        return None;
    }
    if let Some((w_str, h_str)) = trimmed.split_once('x') {
        let width = w_str.trim_end_matches("px").parse::<u32>().ok()?;
        let height = h_str.trim_end_matches("px").parse::<u32>().ok()?;
        if (MIN_RESIZE_PX..=MAX_RESIZE_PX).contains(&width)
            && (MIN_RESIZE_PX..=MAX_RESIZE_PX).contains(&height)
        {
            return Some(ImageOp::ResizeFit { width, height });
        }
        return None;
    }
    let width = trimmed.trim_end_matches("px").parse::<u32>().ok()?;
    if (MIN_RESIZE_PX..=MAX_RESIZE_PX).contains(&width) {
        return Some(ImageOp::ResizeWidth(width));
    }
    None
}

/// Computes a deterministic, collision-safe output path next to `input` (or in `output_dir` when
/// provided, such as for clipboard-stored images). Never returns `input` itself and never returns
/// a path that already exists on disk.
#[must_use]
pub fn compute_output_path(
    input: &Path,
    op: ImageOp,
    output_dir: Option<&Path>,
) -> Option<PathBuf> {
    if has_traversal(input) {
        return None;
    }
    let dir = output_dir
        .filter(|d| !has_traversal(d) && !is_protected_dir(d))
        .or_else(|| input.parent().filter(|p| !is_protected_dir(p)))?;
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("image");
    let orig_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| is_supported_image_extension(e))
        .unwrap_or_else(|| "png".to_owned());

    let target_ext = match op {
        ImageOp::Convert(fmt) => fmt.extension(),
        ImageOp::RemoveBackground => "png",
        ImageOp::ResizeWidth(_)
        | ImageOp::ResizeFit { .. }
        | ImageOp::ResizePercent(_)
        | ImageOp::Compress(_) => orig_ext.as_str(),
    };

    let base_stem = format!("{stem}{}", op.suffix());
    let first = dir.join(format!("{base_stem}.{target_ext}"));
    if first != input && !first.exists() {
        return Some(first);
    }

    for n in 2..=999_u32 {
        let candidate = dir.join(format!("{base_stem}_{n}.{target_ext}"));
        if candidate != input && !candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
const DEFAULT_PRESETS: &[ImageOp] = &[
    ImageOp::RemoveBackground,
    ImageOp::ResizeWidth(1200),
    ImageOp::ResizePercent(50),
    ImageOp::Compress(80),
    ImageOp::Convert(ImageFormat::Webp),
    ImageOp::Convert(ImageFormat::Png),
    ImageOp::Convert(ImageFormat::Jpg),
];

// Linux has no built-in Vision subject-isolation API, so omit Remove Background from default presets.
#[cfg(target_os = "linux")]
const DEFAULT_PRESETS: &[ImageOp] = &[
    ImageOp::ResizeWidth(1200),
    ImageOp::ResizePercent(50),
    ImageOp::Compress(80),
    ImageOp::Convert(ImageFormat::Webp),
    ImageOp::Convert(ImageFormat::Png),
    ImageOp::Convert(ImageFormat::Jpg),
];

/// Built-in Fast Image Tools plugin (`Scope::ImageTools`).
pub struct ImageToolsPlugin {
    enabled: bool,
    file_selection: Arc<FileSelectionPlugin>,
    clipboard: Arc<ClipboardPlugin>,
    home: Option<PathBuf>,
    last_jobs: Arc<Mutex<Vec<PlannedRow>>>,
}

impl std::fmt::Debug for ImageToolsPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageToolsPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl ImageToolsPlugin {
    /// Creates an Image Tools plugin backed by active selection and clipboard image snapshots.
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        file_selection: Arc<FileSelectionPlugin>,
        clipboard: Arc<ClipboardPlugin>,
        home: Option<PathBuf>,
    ) -> Self {
        Self {
            enabled,
            file_selection,
            clipboard,
            home,
            last_jobs: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn resolve_targets(
        &self,
        explicit: Option<&Path>,
    ) -> (Vec<PathBuf>, Option<PathBuf>, &'static str) {
        if let Some(path) = explicit {
            return (vec![path.to_path_buf()], None, "Path");
        }
        let selected: Vec<PathBuf> = self
            .file_selection
            .selected_paths()
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| is_supported_image_path(p))
            .take(MAX_IMAGE_BATCH)
            .collect();
        if !selected.is_empty() {
            return (selected, None, "Selection");
        }
        for snap in self.clipboard.snapshot_for_plugin("", 4) {
            if let Some(img_path) = snap.image_path
                && img_path.is_file()
            {
                let out_dir = self
                    .home
                    .as_deref()
                    .map(|h| h.join("Desktop"))
                    .filter(|d| d.is_dir())
                    .or_else(|| self.home.clone());
                return (vec![img_path], out_dir, "Clipboard");
            }
        }
        (Vec::new(), None, "")
    }
}

impl Plugin for ImageToolsPlugin {
    fn id(&self) -> u16 {
        PluginId::IMAGE_TOOLS
    }

    fn name(&self) -> &'static str {
        "image_tools"
    }

    fn scope(&self) -> Scope {
        Scope::ImageTools
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::ImageTools
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::ImageTools
    }

    fn learns(&self) -> bool {
        false
    }

    fn allows_shortcut(&self, _stable_id: &str) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let (sel_targets, sel_out_dir, sel_source) = self.resolve_targets(None);
        Arc::new(ImageToolsView {
            home: self.home.clone(),
            fallback_targets: sel_targets,
            fallback_out_dir: sel_out_dir,
            fallback_source: sel_source,
            last_jobs: Arc::clone(&self.last_jobs),
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id.starts_with("job.") {
            out.push(RUN_IMAGE_TOOL);
            out.push(COPY_OUTPUT_PATH);
        }
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if stable_id == "info.empty" {
            return Ok(Action::None);
        }
        let guard = crate::sync::lock(&self.last_jobs);
        let Some(row) = guard.iter().find(|r| r.stable_id == stable_id).cloned() else {
            return Err(Error::NotFound {
                what: "image_tools",
            });
        };
        drop(guard);

        match pick {
            Pick::Primary => match row.program_key {
                Some(key) => Ok(Action::RunProgram(key)),
                None => Ok(Action::None),
            },
            Pick::Alternate => match row.first_output {
                Some(path) => Ok(Action::CopyText(path)),
                None => Ok(Action::None),
            },
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PlannedRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    program_key: Option<String>,
    first_output: Option<String>,
}

struct ImageToolsView {
    home: Option<PathBuf>,
    fallback_targets: Vec<PathBuf>,
    fallback_out_dir: Option<PathBuf>,
    fallback_source: &'static str,
    last_jobs: Arc<Mutex<Vec<PlannedRow>>>,
    cached: Mutex<Option<(String, Vec<PlannedRow>)>>,
}

impl ImageToolsView {
    fn build_rows(&self, raw_query: &str) -> Vec<PlannedRow> {
        let parsed = parse_image_query(raw_query, self.home.as_deref());
        let (targets, out_dir, source): (Vec<PathBuf>, Option<&Path>, &str) =
            if let Some(explicit) = parsed.explicit_path {
                (vec![explicit], None, "Path")
            } else {
                (
                    self.fallback_targets.clone(),
                    self.fallback_out_dir.as_deref(),
                    self.fallback_source,
                )
            };

        if targets.is_empty() {
            return vec![PlannedRow {
                stable_id: "info.empty".to_owned(),
                title: "No Image Selected".to_owned(),
                subtitle: if cfg!(target_os = "linux") {
                    "Select an image in your file manager, copy an image, or type e.g. resize 1200 ~/photo.png"
                } else {
                    "Select an image in Finder, copy an image, or type e.g. resize 1200 ~/photo.png"
                }
                .to_owned(),
                accessory: String::new(),
                program_key: None,
                first_output: None,
            }];
        }

        let ops: Vec<ImageOp> = if let Some(op) = parsed.op {
            vec![op]
        } else {
            DEFAULT_PRESETS
                .iter()
                .copied()
                .filter(|op| {
                    if parsed.filter.is_empty() {
                        return true;
                    }
                    let haystack = format!("{} {}", op.title_for(targets.len()), op.accessory())
                        .to_ascii_lowercase();
                    parsed
                        .filter
                        .split_whitespace()
                        .all(|word| haystack.contains(word))
                })
                .collect()
        };

        let mut rows = Vec::with_capacity(ops.len());
        for (idx, op) in ops.into_iter().enumerate() {
            let mut items = Vec::with_capacity(targets.len());
            for input in &targets {
                let Some(output) = compute_output_path(input, op, out_dir) else {
                    continue;
                };
                items.push(ImageToolItem {
                    input: input.to_string_lossy().into_owned(),
                    output: output.to_string_lossy().into_owned(),
                });
            }
            if items.is_empty() {
                continue;
            }
            let first_out_name = Path::new(&items[0].output)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("output")
                .to_owned();
            let first_output = Some(items[0].output.clone());
            let subtitle = if items.len() == 1 {
                format!("{source} -> {first_out_name}")
            } else {
                format!("{source}: {} files -> {first_out_name}, ...", items.len())
            };
            let job = ImageToolJob::from_op(op, items);
            rows.push(PlannedRow {
                stable_id: format!("job.{idx}"),
                title: op.title_for(targets.len()),
                subtitle,
                accessory: op.accessory(),
                program_key: job.to_program_key(),
                first_output,
            });
        }

        crate::sync::lock(&self.last_jobs).clone_from(&rows);
        rows
    }
}

impl PluginView for ImageToolsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = crate::sync::lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.build_rows(q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::IMAGE_TOOLS,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let mut guard = crate::sync::lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            let evaluated = self.build_rows(input.raw);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);
        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.icon_key.clear();
        scratch.icon_key.push_str("files.image_tools");
        scratch.accessory = item.accessory;
        scratch.stable_id = item.stable_id;
        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}
