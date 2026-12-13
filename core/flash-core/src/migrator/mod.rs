//! 30-Second Full Migrator: dry-run preview and atomic apply across snippets, quicklinks,
//! aliases, hotkeys, and saved window layouts.
//!
//! Supports neutral JSON archives, ZIP/gzip containers, optional encrypted envelopes, CSV tables,
//! and Flash export backups with strict 16 MiB input bounds, zero external crate additions, and
//! zero logging of user paths, passphrases, or item contents.

pub mod apply;
pub mod archive;
pub mod formats;
pub mod inflate;
pub mod normalize;
mod plan_shortcuts;
#[cfg(test)]
mod tests;

use std::fs;
use std::io::Read as _;
use std::path::Path;

use flash_plugin_protocol::base64::decode as b64_decode;
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::plugins::windows::WindowLayoutDraft;

/// Maximum input file or payload size accepted by the migrator (16 MiB).
pub const MAX_MIGRATOR_FILE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum total decompressed payload bytes extracted from ZIP or gzip archives (32 MiB).
pub const MAX_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;
/// Maximum archive entries scanned in one ZIP container.
pub const MAX_ARCHIVE_ENTRIES: usize = 2_000;
/// Maximum total candidate items processed in one migration request.
pub const MAX_MIGRATOR_ITEMS: usize = 20_000;
/// Maximum sample items returned in a preview response.
pub const MAX_SAMPLE_ITEMS: usize = 200;
/// Maximum conflicts returned in a preview response.
pub const MAX_REPORTED_CONFLICTS: usize = 500;
/// Maximum warnings returned in a preview or apply response.
pub const MAX_REPORTED_WARNINGS: usize = 200;

/// Supported neutral migration format identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigratorFormatId {
    /// Detect the format automatically from magic bytes and document structure.
    #[default]
    Auto,
    /// External Launcher JSON Archive (plain JSON, gzip, ZIP, or encrypted envelope).
    LauncherArchive,
    /// Snippets Archive (JSON or ZIP bundle of snippet objects and optional web searches).
    AlfredSnippets,
    /// Flat Quicklinks or Snippets JSON array.
    QuicklinksJson,
    /// RFC 4180 CSV file of snippets or quicklinks.
    SnippetsCsv,
    /// Flash Export JSON (`flash-backup` or `.flashbackup` encrypted archive).
    FlashExport,
}

impl MigratorFormatId {
    /// Canonical `snake_case` format identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::LauncherArchive => "launcher_archive",
            Self::AlfredSnippets => "alfred_snippets",
            Self::QuicklinksJson => "quicklinks_json",
            Self::SnippetsCsv => "snippets_csv",
            Self::FlashExport => "flash_export",
        }
    }

    /// Human-readable neutral display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto-Detect Format",
            Self::LauncherArchive => "External Launcher JSON Archive",
            Self::AlfredSnippets => "Snippets Archive",
            Self::QuicklinksJson => "Quicklinks JSON",
            Self::SnippetsCsv => "Snippets CSV",
            Self::FlashExport => "Flash Export JSON",
        }
    }

    /// Parses a format string, accepting neutral identifiers and friendly aliases.
    pub fn parse_opt(raw: Option<&str>) -> Result<Self, Error> {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::Auto);
        };
        match raw.to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "launcher_archive" | "external_archive" => Ok(Self::LauncherArchive),
            "alfred_snippets" | "alfred_bundle" => Ok(Self::AlfredSnippets),
            "quicklinks_json" | "quicklinks_snippets_json" => Ok(Self::QuicklinksJson),
            "snippets_csv" | "csv" => Ok(Self::SnippetsCsv),
            "flash_export" | "flash_backup" => Ok(Self::FlashExport),
            _ => Err(Error::InvalidArgument {
                what: "migrator format",
            }),
        }
    }
}

/// Public format metadata returned by `{"op": "formats"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormatDescriptor {
    /// Stable format identifier.
    pub id: &'static str,
    /// Human-readable neutral format label.
    pub label: &'static str,
    /// Common file extensions accepted by this format.
    pub extensions: &'static [&'static str],
    /// Categories supported by this format.
    pub supports: &'static [&'static str],
}

/// Returns the static metadata table for all supported neutral migrator formats.
#[must_use]
pub fn supported_formats() -> &'static [FormatDescriptor] {
    const ALL_FIVE: &[&str] = &[
        "snippets",
        "quicklinks",
        "aliases",
        "hotkeys",
        "window_layouts",
    ];
    const SNIPPETS_AND_QUICKLINKS: &[&str] = &["snippets", "quicklinks"];
    const FORMATS: &[FormatDescriptor] = &[
        FormatDescriptor {
            id: "auto",
            label: "Auto-Detect Format",
            extensions: &["json", "csv", "zip", "gz", "flashbackup", "config"],
            supports: ALL_FIVE,
        },
        FormatDescriptor {
            id: "launcher_archive",
            label: "External Launcher JSON Archive",
            extensions: &["json", "zip", "gz", "config"],
            supports: ALL_FIVE,
        },
        FormatDescriptor {
            id: "alfred_snippets",
            label: "Snippets Archive",
            extensions: &["zip", "json", "alfredsnippets"],
            supports: SNIPPETS_AND_QUICKLINKS,
        },
        FormatDescriptor {
            id: "quicklinks_json",
            label: "Quicklinks JSON",
            extensions: &["json"],
            supports: SNIPPETS_AND_QUICKLINKS,
        },
        FormatDescriptor {
            id: "snippets_csv",
            label: "Snippets CSV",
            extensions: &["csv"],
            supports: SNIPPETS_AND_QUICKLINKS,
        },
        FormatDescriptor {
            id: "flash_export",
            label: "Flash Export JSON",
            extensions: &["json", "flashbackup"],
            supports: ALL_FIVE,
        },
    ];
    FORMATS
}

/// Conflict resolution strategy when an incoming item collides with live Core state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Leave the existing item untouched and skip the incoming duplicate.
    #[default]
    Skip,
    /// Replace the existing item in place with the incoming values.
    Overwrite,
    /// Keep the existing item and import the incoming item alongside it (disambiguating names).
    KeepBoth,
}

impl ConflictPolicy {
    /// Canonical string identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Overwrite => "overwrite",
            Self::KeepBoth => "keep_both",
        }
    }

    /// Parses an optional policy string (`"skip"`, `"overwrite"`, `"keep_both"`).
    pub fn parse_opt(raw: Option<&str>) -> Result<Self, Error> {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::Skip);
        };
        match raw.to_ascii_lowercase().as_str() {
            "skip" => Ok(Self::Skip),
            "overwrite" => Ok(Self::Overwrite),
            "keep_both" => Ok(Self::KeepBoth),
            _ => Err(Error::InvalidArgument {
                what: "conflict_policy",
            }),
        }
    }
}

/// Per-category inclusion switches for preview and apply operations.
#[expect(
    clippy::struct_excessive_bools,
    reason = "five independent migration category filter switches"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryInclude {
    /// Include text snippets.
    #[serde(default = "default_true")]
    pub snippets: bool,
    /// Include quicklinks.
    #[serde(default = "default_true")]
    pub quicklinks: bool,
    /// Include command/item aliases.
    #[serde(default = "default_true")]
    pub aliases: bool,
    /// Include global hotkeys.
    #[serde(default = "default_true")]
    pub hotkeys: bool,
    /// Include saved window layouts.
    #[serde(default = "default_true")]
    pub window_layouts: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for CategoryInclude {
    fn default() -> Self {
        Self {
            snippets: true,
            quicklinks: true,
            aliases: true,
            hotkeys: true,
            window_layouts: true,
        }
    }
}

/// Counts broken down across all five migrator categories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryCounts {
    /// Number of snippets.
    pub snippets: u32,
    /// Number of quicklinks.
    pub quicklinks: u32,
    /// Number of aliases.
    pub aliases: u32,
    /// Number of hotkeys.
    pub hotkeys: u32,
    /// Number of saved window layouts.
    pub window_layouts: u32,
}

impl CategoryCounts {
    /// Total across all five categories.
    #[must_use]
    pub const fn total(self) -> u32 {
        self.snippets
            .saturating_add(self.quicklinks)
            .saturating_add(self.aliases)
            .saturating_add(self.hotkeys)
            .saturating_add(self.window_layouts)
    }
}

/// Aggregate preview action counts across all categories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionableCounts {
    /// Items that will be imported as brand new entries.
    pub import_new: u32,
    /// Existing items that will be overwritten in place.
    pub overwrite: u32,
    /// Conflicting or duplicate items that will be skipped.
    pub skip: u32,
    /// Conflicting items that will be imported alongside existing entries.
    pub keep_both: u32,
    /// Items rejected during validation with a warning.
    pub invalid: u32,
}

/// One detected conflict between an incoming item and current Core state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigratorConflict {
    /// Category (`"snippet"`, `"quicklink"`, `"alias"`, `"hotkey"`, `"window_layout"`).
    pub kind: &'static str,
    /// Colliding identifier (keyword, name, alias, combo, or layout name).
    pub key: String,
    /// Summary of the currently stored item.
    pub existing: String,
    /// Summary of the incoming item.
    pub incoming: String,
    /// Effective resolution under the selected `conflict_policy`.
    pub resolution: &'static str,
}

/// One sample row shown in a dry-run migration preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigratorSampleItem {
    /// Category (`"snippet"`, `"quicklink"`, `"alias"`, `"hotkey"`, `"window_layout"`).
    pub kind: &'static str,
    /// Human-readable item title.
    pub title: String,
    /// Secondary detail (keyword, URL, target, combo, or window count).
    pub detail: String,
    /// Preview outcome (`"new"`, `"overwrite"`, `"skip"`, `"keep_both"`).
    pub status: &'static str,
}

/// Dry-run preview report returned by `{"op": "preview", ...}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MigratorPreviewReport {
    /// Always `true` when preview succeeds.
    pub ok: bool,
    /// Detected or requested format identifier.
    pub detected_format: &'static str,
    /// Human-readable neutral label for `detected_format`.
    pub detected_label: &'static str,
    /// Effective conflict policy used to compute the preview.
    pub conflict_policy: &'static str,
    /// `true` when the input is an encrypted envelope and no passphrase was supplied.
    pub needs_passphrase: bool,
    /// Valid candidate item counts per included category.
    pub counts: CategoryCounts,
    /// Aggregate actionable outcome counts across all categories.
    pub actionable_counts: ActionableCounts,
    /// Detected conflicts against live Core state (capped at [`MAX_REPORTED_CONFLICTS`]).
    pub conflicts: Vec<MigratorConflict>,
    /// Non-fatal validation or parsing warnings (capped at [`MAX_REPORTED_WARNINGS`]).
    pub warnings: Vec<String>,
    /// Representative preview items (capped at [`MAX_SAMPLE_ITEMS`]).
    pub sample_items: Vec<MigratorSampleItem>,
}

/// Result returned by `{"op": "apply", ...}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MigratorApplyReport {
    /// Always `true` when apply succeeds.
    pub ok: bool,
    /// Detected or requested format identifier.
    pub detected_format: &'static str,
    /// Effective conflict policy applied.
    pub conflict_policy: &'static str,
    /// Counts of newly added items (including `keep_both` additions).
    pub imported: CategoryCounts,
    /// Counts of skipped items.
    pub skipped: CategoryCounts,
    /// Counts of existing items overwritten in place.
    pub overwritten: CategoryCounts,
    /// Non-fatal warnings recorded during parsing or resolution.
    pub warnings: Vec<String>,
}

/// Normalized incoming snippet candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateSnippet {
    /// Display name.
    pub name: String,
    /// Trigger keyword (empty if keyword-less).
    pub keyword: String,
    /// Expansion body text.
    pub text: String,
    /// Tag list.
    pub tags: Vec<String>,
}

/// Normalized incoming quicklink candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateQuicklink {
    /// Display name.
    pub name: String,
    /// URL or file/folder path template.
    pub link: String,
    /// Optional Open With app stable id (already matched or empty).
    pub open_with: String,
    /// Tag list.
    pub tags: Vec<String>,
    /// Where a web quicklink opens (`0` = default browser, `1` = Flash panel).
    pub opens_in: u32,
    /// Prefer focusing an existing matching browser tab.
    pub prefer_existing_tab: bool,
}

/// Normalized incoming alias candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateAlias {
    /// Target item key (`<plugin>:<stable_id>`).
    pub item_key: String,
    /// Raw alias string.
    pub alias: String,
}

/// Normalized incoming hotkey candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateHotkey {
    /// Target item key (`<plugin>:<stable_id>`).
    pub item_key: String,
    /// Raw shortcut combo string before canonicalization.
    pub combo: String,
}

/// Normalized incoming saved window layout candidate.
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateLayout {
    /// Layout draft ready for `WindowsPlugin::save_layout` (`layout_id == 0`).
    pub draft: WindowLayoutDraft,
}

/// Parsed raw migration archive before live-state conflict resolution.
#[derive(Debug, Clone, Default)]
pub struct ParsedArchive {
    /// Detected format identifier.
    pub detected_format: MigratorFormatId,
    /// True when the input is encrypted and requires a passphrase before parsing.
    pub needs_passphrase: bool,
    /// Candidate snippets.
    pub snippets: Vec<CandidateSnippet>,
    /// Candidate quicklinks.
    pub quicklinks: Vec<CandidateQuicklink>,
    /// Candidate aliases.
    pub aliases: Vec<CandidateAlias>,
    /// Candidate hotkeys.
    pub hotkeys: Vec<CandidateHotkey>,
    /// Candidate window layouts.
    pub window_layouts: Vec<CandidateLayout>,
    /// Non-fatal parse warnings.
    pub warnings: Vec<String>,
}

impl ParsedArchive {
    /// Appends a warning up to [`MAX_REPORTED_WARNINGS`].
    pub(crate) fn push_warning(&mut self, msg: impl Into<String>) {
        if self.warnings.len() < MAX_REPORTED_WARNINGS {
            self.warnings.push(msg.into());
        }
    }

    /// Total candidate items across all five categories.
    #[must_use]
    pub fn total_items(&self) -> usize {
        self.snippets
            .len()
            .saturating_add(self.quicklinks.len())
            .saturating_add(self.aliases.len())
            .saturating_add(self.hotkeys.len())
            .saturating_add(self.window_layouts.len())
    }
}

/// Reads raw migration input bytes from `path`, `content`, or `content_base64`, strictly
/// enforcing the 16 MiB size cap BEFORE reading file contents into memory.
pub fn read_bounded_input(
    path: Option<&str>,
    content: Option<&str>,
    content_base64: Option<&str>,
) -> Result<(Vec<u8>, Option<String>), Error> {
    let sources = usize::from(path.is_some())
        + usize::from(content.is_some())
        + usize::from(content_base64.is_some());
    if sources != 1 {
        return Err(Error::InvalidArgument {
            what: "provide exactly one of path, content, or content_base64",
        });
    }

    if let Some(raw_text) = content {
        if raw_text.len() > MAX_MIGRATOR_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "migration input exceeds 16 MiB limit",
            });
        }
        return Ok((raw_text.as_bytes().to_vec(), None));
    }

    if let Some(b64) = content_base64 {
        // Base64 expands 3 bytes to 4 chars; cap encoded input before decoding.
        let max_b64 = (MAX_MIGRATOR_FILE_BYTES / 3).saturating_mul(4) + 16;
        if b64.len() > max_b64 {
            return Err(Error::InvalidArgument {
                what: "migration input exceeds 16 MiB limit",
            });
        }
        let decoded = b64_decode(b64.trim()).map_err(|_| Error::InvalidArgument {
            what: "invalid base64 content",
        })?;
        if decoded.len() > MAX_MIGRATOR_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "migration input exceeds 16 MiB limit",
            });
        }
        return Ok((decoded, None));
    }

    let path_str = path.ok_or(Error::InvalidArgument { what: "path" })?.trim();
    if path_str.is_empty() || path_str.contains('\0') {
        return Err(Error::InvalidArgument { what: "path" });
    }
    let file_path = Path::new(path_str);
    let meta = fs::metadata(file_path).map_err(|source| Error::Io {
        context: "reading migration file metadata",
        source,
    })?;
    if !meta.is_file() {
        return Err(Error::InvalidArgument {
            what: "migration path is not a regular file",
        });
    }
    if meta.len() > MAX_MIGRATOR_FILE_BYTES as u64 {
        return Err(Error::InvalidArgument {
            what: "migration file exceeds 16 MiB limit",
        });
    }
    let file = fs::File::open(file_path).map_err(|source| Error::Io {
        context: "opening migration file",
        source,
    })?;
    let cap_plus_one = (MAX_MIGRATOR_FILE_BYTES as u64).saturating_add(1);
    let mut reader = file.take(cap_plus_one);
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    reader.read_to_end(&mut buf).map_err(|source| Error::Io {
        context: "reading migration file",
        source,
    })?;
    if buf.len() > MAX_MIGRATOR_FILE_BYTES {
        return Err(Error::InvalidArgument {
            what: "migration file exceeds 16 MiB limit",
        });
    }
    let ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    Ok((buf, ext))
}
