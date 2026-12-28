//! Pure-Rust One-Click Desktop Tidy engine:
//! - Classifies top-level Desktop files into clean category folders (`Images`, `Documents`,
//!   `Archives`, `Videos`, `Audio`, `Code`, `Installers`, `Other`).
//! - Never moves directories, `.app` bundles, symlinks, `.lnk`/`.url` shortcuts, `desktop.ini`,
//!   hidden dotfiles, or macOS `SF_DATALESS` cloud placeholders.
//! - Mandatory dry-run planner (`plan_desktop_tidy`).
//! - Conflict-safe apply (`name (2).ext`) with atomic `desktop_tidy_undo.json` persistence
//!   and full `undo_last_tidy` restoration.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, Metadata};
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::plugins::no_clobber;

#[cfg(test)]
mod tests;

/// Undo manifest filename stored inside `CoreConfig.data_dir`.
pub const UNDO_FILENAME: &str = "desktop_tidy_undo.json";

#[cfg(target_os = "macos")]
const SF_DATALESS: u32 = 0x4000_0000;

/// Moves covered by one write of the undo record. The record is rewritten whole, so one write
/// per move would cost the square of the batch on a crowded Desktop; this many is also the most
/// journaled moves a crash can leave unmade, which undo skips because their target is missing.
const JOURNAL_CHUNK: usize = 64;

#[cfg(test)]
thread_local! {
    // Undo record writes made on this thread, so a test can check how often a batch writes.
    static UNDO_WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Target category folder for a top-level Desktop file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TidyCategory {
    /// Raster and vector images.
    Images,
    /// Office documents, PDFs, notes, and spreadsheets.
    Documents,
    /// Compressed archive containers.
    Archives,
    /// Video recordings and clips.
    Videos,
    /// Music and audio recordings.
    Audio,
    /// Source code, scripts, and structured config files.
    Code,
    /// Platform installers and disk images.
    Installers,
    /// Everything that does not match a specialized category.
    Other,
}

impl TidyCategory {
    /// Subfolder name created under Desktop for this category.
    #[must_use]
    pub const fn folder_name(self) -> &'static str {
        match self {
            Self::Images => "Images",
            Self::Documents => "Documents",
            Self::Archives => "Archives",
            Self::Videos => "Videos",
            Self::Audio => "Audio",
            Self::Code => "Code",
            Self::Installers => "Installers",
            Self::Other => "Other",
        }
    }

    /// Classifies a file extension (case-insensitive, without leading dot).
    #[must_use]
    pub fn classify_extension(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "heif" | "bmp" | "tiff" | "tif"
            | "svg" | "ico" | "raw" | "cr2" | "nef" | "arw" | "avif" | "psd" => Self::Images,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf"
            | "csv" | "pages" | "numbers" | "key" | "odt" | "ods" | "odp" | "epub" => {
                Self::Documents
            }
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" | "lz4" => {
                Self::Archives
            }
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" | "flv" => Self::Videos,
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "aiff" | "wma" => Self::Audio,
            "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "mts" | "py" | "swift" | "cs" | "c"
            | "h" | "cpp" | "hpp" | "go" | "java" | "kt" | "rb" | "php" | "sh" | "zsh" | "bash"
            | "ps1" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "scss"
            | "sql" => Self::Code,
            "dmg" | "pkg" | "msi" | "exe" | "appimage" | "deb" | "rpm" | "iso" | "msix" => {
                Self::Installers
            }
            _ => Self::Other,
        }
    }
}

/// One planned top-level file move produced by `plan_desktop_tidy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedMove {
    /// Original file path on the Desktop.
    pub from: PathBuf,
    /// Destination path inside the category subfolder.
    pub to: PathBuf,
    /// Original filename without directory components.
    pub file_name: String,
    /// Assigned category folder.
    pub category: TidyCategory,
    /// File byte length.
    pub size: u64,
}

/// Per-category aggregate counts for the dry-run preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategorySummary {
    /// Category represented by this bucket.
    pub category: TidyCategory,
    /// Number of files moving into this category.
    pub count: usize,
    /// Combined byte size of files in this category.
    pub total_bytes: u64,
}

/// Dry-run plan listing every file that would be moved and why others were skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TidyPlan {
    /// Root Desktop directory scanned.
    pub desktop_dir: PathBuf,
    /// Ordered list of planned file moves.
    pub moves: Vec<PlannedMove>,
    /// Per-category counts and sizes.
    pub summaries: Vec<CategorySummary>,
    /// Count of protected top-level items left untouched.
    pub skipped_protected: usize,
}

/// One recorded `(from, to)` move stored in `desktop_tidy_undo.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoPair {
    /// Original Desktop path before tidying.
    pub from: PathBuf,
    /// Path where the file was placed during tidy.
    pub to: PathBuf,
}

/// Atomic JSON undo log written by `apply_desktop_tidy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoRecord {
    /// Creation timestamp in whole Unix seconds.
    pub created_unix_secs: u64,
    /// Desktop directory that was tidied.
    pub desktop_dir: PathBuf,
    /// All recorded file moves in execution order.
    pub moves: Vec<UndoPair>,
}

/// Result of executing `apply_desktop_tidy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOutcome {
    /// Number of files moved into category folders.
    pub moved: usize,
    /// Total bytes moved.
    pub total_bytes: u64,
    /// Path to the persisted atomic undo manifest.
    pub undo_path: PathBuf,
}

/// Result of executing `undo_last_tidy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoOutcome {
    /// Number of files successfully restored to Desktop.
    pub restored: usize,
    /// Number of recorded files already missing at their tidied location.
    pub skipped_missing: usize,
}

/// Returns the user's default Desktop directory if present.
#[must_use]
pub fn default_desktop_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| PathBuf::from(h).join("Desktop"))
        .filter(|p| p.is_dir())
}

/// Computes a non-destructive dry-run plan for top-level files in `desktop_dir`.
/// Never creates folders or moves files on disk.
pub fn plan_desktop_tidy(desktop_dir: &Path) -> Result<TidyPlan, Error> {
    if !desktop_dir.is_dir() {
        return Err(Error::NotFound {
            what: "desktop_dir",
        });
    }

    let entries = fs::read_dir(desktop_dir).map_err(|source| Error::Io {
        context: "reading desktop",
        source,
    })?;

    let mut raw_paths: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        raw_paths.push(entry.path());
    }
    raw_paths.sort();

    let mut moves = Vec::new();
    let mut reserved: HashSet<PathBuf> = HashSet::new();
    let mut by_cat: BTreeMap<TidyCategory, (usize, u64)> = BTreeMap::new();
    let mut skipped_protected = 0usize;

    for path in raw_paths {
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let file_name = name_os.to_string_lossy().to_string();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_protected_entry(&file_name, &meta) {
            skipped_protected += 1;
            continue;
        }

        let ext = path
            .extension()
            .map_or("", |e| e.to_str().unwrap_or_default());
        let category = TidyCategory::classify_extension(ext);
        let dest_dir = desktop_dir.join(category.folder_name());
        let dest_path = resolve_unique_destination(&dest_dir, &file_name, &mut reserved);
        let size = meta.len();

        let agg = by_cat.entry(category).or_insert((0, 0));
        agg.0 += 1;
        agg.1 = agg.1.saturating_add(size);

        moves.push(PlannedMove {
            from: path,
            to: dest_path,
            file_name,
            category,
            size,
        });
    }

    let summaries = by_cat
        .into_iter()
        .map(|(category, (count, total_bytes))| CategorySummary {
            category,
            count,
            total_bytes,
        })
        .collect();

    Ok(TidyPlan {
        desktop_dir: desktop_dir.to_path_buf(),
        moves,
        summaries,
        skipped_protected,
    })
}

/// Applies the Desktop Tidy plan, creating category subfolders, resolving name collisions with
/// `name (2).ext`, and atomically persisting `desktop_tidy_undo.json` in `data_dir`.
pub fn apply_desktop_tidy(desktop_dir: &Path, data_dir: &Path) -> Result<ApplyOutcome, Error> {
    let plan = plan_desktop_tidy(desktop_dir)?;
    apply_tidy_plan(&plan, data_dir)
}

fn apply_tidy_plan(plan: &TidyPlan, data_dir: &Path) -> Result<ApplyOutcome, Error> {
    let undo_path = data_dir.join(UNDO_FILENAME);
    if plan.moves.is_empty() {
        return Ok(ApplyOutcome {
            moved: 0,
            total_bytes: 0,
            undo_path,
        });
    }

    let mut journal = TidyJournal::start(&undo_path, &plan.desktop_dir);
    let mut moved = 0usize;
    let mut total_bytes = 0u64;
    let mut reserved: HashSet<PathBuf> = HashSet::new();

    for chunk in plan.moves.chunks(JOURNAL_CHUNK) {
        let targets = resolve_chunk_targets(chunk, &mut reserved)?;
        journal.record_ahead(targets.iter().map(|(planned, to)| UndoPair {
            from: planned.from.clone(),
            to: to.clone(),
        }))?;
        for (planned, final_dest) in &targets {
            if let Err(source) = no_clobber::move_file_no_clobber(&planned.from, final_dest) {
                // Entries left behind by a failed rewrite are harmless: undo skips entries whose
                // tidied file is missing, and the move error is the one the user must see.
                let _ = journal.keep_first(moved);
                return Err(Error::Io {
                    context: "moving tidy file",
                    source,
                });
            }
            moved += 1;
            total_bytes = total_bytes.saturating_add(planned.size);
        }
    }

    Ok(ApplyOutcome {
        moved,
        total_bytes,
        undo_path,
    })
}

/// Creates the category folders of `chunk` and picks each move's final target, checked again
/// right before moving in case the disk changed since planning.
fn resolve_chunk_targets<'a>(
    chunk: &'a [PlannedMove],
    reserved: &mut HashSet<PathBuf>,
) -> Result<Vec<(&'a PlannedMove, PathBuf)>, Error> {
    let mut targets = Vec::with_capacity(chunk.len());
    for planned in chunk {
        let Some(dest_dir) = planned.to.parent() else {
            continue;
        };
        fs::create_dir_all(dest_dir).map_err(|source| Error::Io {
            context: "creating desktop category folder",
            source,
        })?;
        let final_dest = resolve_unique_destination(dest_dir, &planned.file_name, reserved);
        targets.push((planned, final_dest));
    }
    Ok(targets)
}

/// The undo record of the batch in progress. Each chunk of moves is written to disk before its
/// moves happen, so a batch that stops halfway (an error, a crash, the app closing) can still be
/// undone.
struct TidyJournal<'a> {
    path: &'a Path,
    /// The previous batch's record, put back when this batch ends up moving nothing.
    previous: Option<UndoRecord>,
    record: UndoRecord,
}

impl<'a> TidyJournal<'a> {
    fn start(path: &'a Path, desktop_dir: &Path) -> Self {
        let previous = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            path,
            previous,
            record: UndoRecord {
                created_unix_secs: now_unix_secs(),
                desktop_dir: desktop_dir.to_path_buf(),
                moves: Vec::new(),
            },
        }
    }

    fn record_ahead(&mut self, pairs: impl IntoIterator<Item = UndoPair>) -> Result<(), Error> {
        self.record.moves.extend(pairs);
        write_undo_atomic(self.path, &self.record)
    }

    /// Shrinks the record to its first `count` moves, the ones that happened.
    fn keep_first(&mut self, count: usize) -> Result<(), Error> {
        self.record.moves.truncate(count);
        if !self.record.moves.is_empty() {
            return write_undo_atomic(self.path, &self.record);
        }
        match &self.previous {
            Some(previous) => write_undo_atomic(self.path, previous),
            None => fs::remove_file(self.path).map_err(|source| Error::Io {
                context: "removing empty desktop tidy undo log",
                source,
            }),
        }
    }
}

/// Reads the persisted undo record if present.
#[must_use]
pub fn load_undo_record(data_dir: &Path) -> Option<UndoRecord> {
    let path = data_dir.join(UNDO_FILENAME);
    let bytes = fs::read(path).ok()?;
    let record: UndoRecord = serde_json::from_slice(&bytes).ok()?;
    if record.moves.is_empty() {
        None
    } else {
        Some(record)
    }
}

/// Restores every file recorded in `desktop_tidy_undo.json` back to its original Desktop path,
/// cleans up now-empty category folders, and removes the undo manifest.
pub fn undo_last_tidy(data_dir: &Path) -> Result<UndoOutcome, Error> {
    let undo_path = data_dir.join(UNDO_FILENAME);
    let bytes = fs::read(&undo_path).map_err(|_| Error::NotFound {
        what: "desktop_tidy_undo",
    })?;
    let mut record: UndoRecord =
        serde_json::from_slice(&bytes).map_err(|_| Error::InvalidArgument {
            what: "desktop_tidy_undo",
        })?;

    let mut restored = 0usize;
    let mut skipped_missing = 0usize;
    let mut touched_dirs: HashSet<PathBuf> = HashSet::new();
    let mut reserved: HashSet<PathBuf> = HashSet::new();

    while let Some(pair) = record.moves.last().cloned() {
        if fs::symlink_metadata(&pair.to).is_err() {
            skipped_missing += 1;
            record.moves.pop();
            continue;
        }
        if let Some(parent) = pair.to.parent() {
            touched_dirs.insert(parent.to_path_buf());
        }
        let target_dir = pair.from.parent().unwrap_or(&record.desktop_dir);
        let file_name = pair.from.file_name().map_or_else(
            || "restored".to_owned(),
            |n| n.to_string_lossy().to_string(),
        );
        let target = resolve_unique_destination(target_dir, &file_name, &mut reserved);
        if let Err(source) = no_clobber::move_file_no_clobber(&pair.to, &target) {
            // The record is cut to what is still tidied away; the move error is the one to report.
            let _ = write_undo_atomic(&undo_path, &record);
            return Err(Error::Io {
                context: "restoring tidy file",
                source,
            });
        }
        restored += 1;
        record.moves.pop();
        // A restored entry's tidied file is gone, so a rerun skips it even when the record still
        // lists it; the record is only shrunk once per chunk to keep the writes bounded.
        if restored.is_multiple_of(JOURNAL_CHUNK) && !record.moves.is_empty() {
            write_undo_atomic(&undo_path, &record)?;
        }
    }

    // Remove category folders only if they are now completely empty.
    for dir in touched_dirs {
        if dir != record.desktop_dir {
            let _ = fs::remove_dir(&dir);
        }
    }

    let _ = fs::remove_file(&undo_path);

    Ok(UndoOutcome {
        restored,
        skipped_missing,
    })
}

/// Formats a plain-text dry-run summary for clipboard copy or subtitles.
#[must_use]
pub fn format_plan_preview(plan: &TidyPlan) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Desktop Tidy Dry-Run: {} files across {} categories ({} protected items skipped)",
        plan.moves.len(),
        plan.summaries.len(),
        plan.skipped_protected,
    );
    for summary in &plan.summaries {
        let _ = writeln!(
            out,
            "  {} {} -> Desktop/{}",
            summary.count,
            summary.category.folder_name(),
            summary.category.folder_name(),
        );
    }
    for mv in &plan.moves {
        let dest_name = mv
            .to
            .file_name()
            .map_or_else(|| mv.file_name.clone(), |n| n.to_string_lossy().to_string());
        let _ = writeln!(
            out,
            "  {} -> {}/{dest_name}",
            mv.file_name,
            mv.category.folder_name(),
        );
    }
    out
}

/// Returns a short one-line category summary such as `4 Images -> Desktop/Images · 3 Documents -> Desktop/Documents`.
#[must_use]
pub fn compact_summary_line(plan: &TidyPlan) -> String {
    plan.summaries
        .iter()
        .map(|s| {
            format!(
                "{} {} -> Desktop/{}",
                s.count,
                s.category.folder_name(),
                s.category.folder_name()
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Returns true for entries that Desktop Tidy must NEVER move.
#[must_use]
pub fn is_protected_entry(file_name: &str, meta: &Metadata) -> bool {
    if file_name.starts_with('.') {
        return true;
    }
    let ft = meta.file_type();
    if ft.is_symlink() || ft.is_dir() || !ft.is_file() || is_dataless(meta) {
        return true;
    }
    if file_name.eq_ignore_ascii_case("desktop.ini") {
        return true;
    }
    Path::new(file_name).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("app")
            || ext.eq_ignore_ascii_case("lnk")
            || ext.eq_ignore_ascii_case("url")
            || (cfg!(target_os = "linux") && ext.eq_ignore_ascii_case("desktop"))
    })
}

/// Picks `dest_dir/file_name` if free, otherwise `dest_dir/stem (2).ext`, `stem (3).ext`, etc.
#[must_use]
pub fn resolve_unique_destination<S: BuildHasher>(
    dest_dir: &Path,
    file_name: &str,
    reserved: &mut HashSet<PathBuf, S>,
) -> PathBuf {
    let first = dest_dir.join(file_name);
    if !reserved.contains(&first) && fs::symlink_metadata(&first).is_err() {
        reserved.insert(first.clone());
        return first;
    }

    let path_obj = Path::new(file_name);
    let stem = path_obj
        .file_stem()
        .map_or(file_name, |s| s.to_str().unwrap_or(file_name));
    let ext = path_obj.extension().and_then(|e| e.to_str());

    for n in 2u32..=9_999 {
        let candidate_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let candidate = dest_dir.join(candidate_name);
        if !reserved.contains(&candidate) && fs::symlink_metadata(&candidate).is_err() {
            reserved.insert(candidate.clone());
            return candidate;
        }
    }

    let fallback = dest_dir.join(format!("{stem} ({})", now_unix_secs()));
    reserved.insert(fallback.clone());
    fallback
}

fn write_undo_atomic(undo_path: &Path, record: &UndoRecord) -> Result<(), Error> {
    #[cfg(test)]
    UNDO_WRITES.with(|writes| writes.set(writes.get() + 1));
    if let Some(parent) = undo_path.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            context: "creating undo data folder",
            source,
        })?;
    }
    let tmp_path = undo_path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(record).map_err(|e| Error::Io {
        context: "serializing desktop tidy undo log",
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
    })?;
    fs::write(&tmp_path, json).map_err(|source| Error::Io {
        context: "writing desktop tidy undo temp file",
        source,
    })?;
    if fs::rename(&tmp_path, undo_path).is_err() {
        // Windows may refuse rename over an existing file; remove then rename.
        let _ = fs::remove_file(undo_path);
        fs::rename(&tmp_path, undo_path).map_err(|source| Error::Io {
            context: "renaming desktop tidy undo log",
            source,
        })?;
    }
    Ok(())
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(target_os = "macos")]
fn is_dataless(meta: &Metadata) -> bool {
    use std::os::darwin::fs::MetadataExt;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn is_dataless(_meta: &Metadata) -> bool {
    false
}
