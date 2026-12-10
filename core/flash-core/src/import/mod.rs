//! Import preview and apply for Raycast JSON, Flash backup JSON, `TextExpander` CSV, macOS Text
//! Replacements plists, Alfred snippet folders, and Espanso match files/folders.

pub(crate) mod csv;
pub(crate) mod plist;
pub(crate) mod sources;
pub(crate) mod yaml;

use std::collections::HashSet;

use flash_search::{ExpansionMode, KeywordSet, check_keyword};

use crate::abi::RecordKind;
use crate::error::Error;
use crate::plugins::PREVIEW_CHARS;
use crate::plugins::apps::AppsView;
use crate::plugins::quicklinks::{MAX_QUICKLINKS, Quicklink};
use crate::plugins::quicklinks_link::check_link;
use crate::plugins::snippets::{MAX_SNIPPETS, Snippet, check_keyword_field, check_text};
use crate::plugins::user_items;
use crate::tags::normalize_tag_list;

use self::sources::{
    ParsedImport, parse_alfred_folder, parse_espanso_folder, parse_single_file, parse_textexpander,
};

/// Maximum bytes in one imported file (16 MiB).
pub const MAX_IMPORT_FILE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum files in one folder import request.
pub const MAX_IMPORT_FILES: usize = 10_000;
/// Maximum total bytes across all files in one import request (64 MiB).
pub const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum candidate items accepted in one import request (two full stores).
pub const MAX_IMPORT_ITEMS: usize = 20_000;
/// Maximum preview items returned in a `FLASH_LIST_KIND_IMPORT_PREVIEW` block.
pub const MAX_PREVIEW_ITEMS: usize = 200;

/// Where an import request's files came from. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportSource {
    /// Single file auto-detected by content (Raycast JSON, Flash backup, plist, Espanso YAML).
    File = 1,
    /// Alfred snippets folder (`snippets/<collection>/...`).
    Alfred = 2,
    /// Espanso `match/` folder of `.yml`/`.yaml` files.
    Espanso = 3,
    /// `TextExpander` CSV file (headed or headerless).
    TextExpanderCsv = 4,
}

impl ImportSource {
    /// The source with this ABI number, if valid.
    #[must_use]
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Self::File),
            2 => Some(Self::Alfred),
            3 => Some(Self::Espanso),
            4 => Some(Self::TextExpanderCsv),
            _ => None,
        }
    }
}

/// Resolution status of one imported candidate item. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStatus {
    /// Will be added as-is.
    New = 1,
    /// Skipped because an identical item already exists or appeared earlier in the import.
    Duplicate = 2,
    /// Snippet will be added without its keyword because that keyword is in use or conflicts.
    WithoutKeyword = 3,
    /// Skipped because a field failed validation.
    Invalid = 4,
    /// Skipped because the store reached its item cap.
    OverCap = 5,
}

/// One borrowed input file passed to `Core::preview_import` / `Core::apply_import`.
#[derive(Debug, Clone, Copy)]
pub struct ImportFile<'a> {
    /// Relative UTF-8 file name/path.
    pub name: &'a str,
    /// Raw file bytes (UTF-8 or UTF-16).
    pub bytes: &'a [u8],
}

/// Summary counts returned by preview, apply, and restore.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportCounts {
    /// Items added (or to be added) with all fields intact.
    pub added: u32,
    /// Duplicate items skipped.
    pub duplicates: u32,
    /// Snippets added without their keyword because the keyword was in use or conflicted.
    pub without_keyword: u32,
    /// Items skipped due to invalid fields or unsupported source constructs.
    pub invalid: u32,
    /// Items skipped because the store cap was reached.
    pub over_cap: u32,
    /// Source-specific placeholders left literal in imported text.
    pub kept_placeholders: u32,
    /// Source-specific options (such as Espanso `word: true` or unmatched `openWith`) ignored.
    pub options_ignored: u32,
    /// Restore only: `1` when `config.toml` was skipped (backup from another OS).
    pub config_skipped: u32,
}

/// One item in an import preview list (at most [`MAX_PREVIEW_ITEMS`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportItem {
    /// `RecordKind::Snippet` or `RecordKind::Quicklink`.
    pub kind: RecordKind,
    /// Resolution status.
    pub status: ImportStatus,
    /// Display name.
    pub name: String,
    /// Effective keyword (empty for quicklinks or `WithoutKeyword` snippets).
    pub keyword: String,
    /// First line of snippet text cut at 200 chars; empty for quicklinks.
    pub preview: String,
    /// Quicklink URL/path; empty for snippets.
    pub link: String,
    /// LF-joined normalized tags.
    pub tags: String,
}

/// Preview result returned by `Core::import_preview` and `Core::import_apply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    /// Summary counts for the whole import.
    pub counts: ImportCounts,
    /// Preview items (at most [`MAX_PREVIEW_ITEMS`]).
    pub items: Vec<ImportItem>,
}

/// Resolved plan ready for preview display or single-commit application.
pub(crate) struct ImportPlan {
    pub(crate) preview: Vec<ImportItem>,
    pub(crate) counts: ImportCounts,
    pub(crate) new_snippets: Vec<(String, String, String, String)>,
    pub(crate) new_quicklinks: Vec<(String, String, String, String)>,
}

/// Validates file caps, parses `files` for `source`, and computes the exact resolution plan
/// against `existing_snippets` and `existing_quicklinks` under `expansion_mode`.
pub(crate) fn plan_import(
    source: ImportSource,
    files: &[ImportFile<'_>],
    existing_snippets: &[Snippet],
    existing_quicklinks: &[Quicklink],
    apps: Option<&AppsView>,
    expansion_mode: ExpansionMode,
) -> Result<ImportPlan, Error> {
    check_files_caps(files)?;
    let parsed = match source {
        ImportSource::File => {
            if files.len() != 1 {
                return Err(Error::InvalidArgument {
                    what: "import file count",
                });
            }
            parse_single_file(files[0].bytes, apps)?
        }
        ImportSource::TextExpanderCsv => parse_textexpander(files)?,
        ImportSource::Alfred => parse_alfred_folder(files)?,
        ImportSource::Espanso => parse_espanso_folder(files)?,
    };
    plan_from_parsed(
        parsed,
        existing_snippets,
        existing_quicklinks,
        expansion_mode,
    )
}

/// Computes the resolution plan from already-parsed candidates (also used by cross-OS restore).
pub(crate) fn plan_from_parsed(
    parsed: ParsedImport,
    existing_snippets: &[Snippet],
    existing_quicklinks: &[Quicklink],
    expansion_mode: ExpansionMode,
) -> Result<ImportPlan, Error> {
    let total_items = parsed
        .snippets
        .len()
        .saturating_add(parsed.quicklinks.len());
    if total_items > MAX_IMPORT_ITEMS {
        return Err(Error::InvalidArgument {
            what: "too many import items",
        });
    }
    let mut counts = ImportCounts {
        invalid: parsed.invalid_items,
        options_ignored: parsed.options_ignored,
        ..ImportCounts::default()
    };
    let mut preview = Vec::with_capacity(total_items.min(MAX_PREVIEW_ITEMS));
    let mut new_snippets = Vec::new();
    let mut new_quicklinks = Vec::new();

    resolve_snippets(
        parsed.snippets,
        existing_snippets,
        expansion_mode,
        &mut counts,
        &mut preview,
        &mut new_snippets,
    );
    resolve_quicklinks(
        parsed.quicklinks,
        existing_quicklinks,
        &mut counts,
        &mut preview,
        &mut new_quicklinks,
    );

    Ok(ImportPlan {
        preview,
        counts,
        new_snippets,
        new_quicklinks,
    })
}

fn check_files_caps(files: &[ImportFile<'_>]) -> Result<(), Error> {
    if files.is_empty() || files.len() > MAX_IMPORT_FILES {
        return Err(Error::InvalidArgument {
            what: "import file count",
        });
    }
    let mut total = 0_usize;
    for f in files {
        if f.bytes.len() > MAX_IMPORT_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "import file too large",
            });
        }
        total = total.saturating_add(f.bytes.len());
        if total > MAX_IMPORT_BYTES {
            return Err(Error::InvalidArgument {
                what: "import total too large",
            });
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "linear validation and dedup pipeline for imported snippets"
)]
fn resolve_snippets(
    candidates: Vec<csv::RawSnippet>,
    existing: &[Snippet],
    expansion_mode: ExpansionMode,
    counts: &mut ImportCounts,
    preview: &mut Vec<ImportItem>,
    out: &mut Vec<(String, String, String, String)>,
) {
    let mut seen: HashSet<(String, String, String)> = existing
        .iter()
        .map(|s| (s.name.clone(), s.keyword.clone(), s.text.clone()))
        .collect();
    let mut total_count = existing.len();
    // Accepted candidates that carry a syntactically valid non-empty keyword, paired with their
    // indices in `out` and (if within `MAX_PREVIEW_ITEMS`) `preview`.
    let mut pending_kw_check: Vec<(usize, Option<usize>)> = Vec::new();

    for raw in candidates {
        counts.kept_placeholders = counts
            .kept_placeholders
            .saturating_add(raw.kept_placeholders);
        counts.options_ignored = counts.options_ignored.saturating_add(raw.options_ignored);
        let Ok(name_ref) = user_items::check_name(&raw.name, "snippet name") else {
            counts.invalid = counts.invalid.saturating_add(1);
            push_preview_snippet(
                preview,
                ImportStatus::Invalid,
                &raw.name,
                &raw.keyword,
                &raw.text,
                "",
            );
            continue;
        };
        let name = name_ref.to_owned();
        if check_text(&raw.text).is_err() {
            counts.invalid = counts.invalid.saturating_add(1);
            push_preview_snippet(
                preview,
                ImportStatus::Invalid,
                &name,
                &raw.keyword,
                &raw.text,
                "",
            );
            continue;
        }
        let Ok(tags) = normalize_tag_list(raw.tags.iter().map(String::as_str), "snippet tags")
        else {
            counts.invalid = counts.invalid.saturating_add(1);
            push_preview_snippet(
                preview,
                ImportStatus::Invalid,
                &name,
                &raw.keyword,
                &raw.text,
                "",
            );
            continue;
        };
        let triple = (name.clone(), raw.keyword.clone(), raw.text.clone());
        if seen.contains(&triple) {
            counts.duplicates = counts.duplicates.saturating_add(1);
            push_preview_snippet(
                preview,
                ImportStatus::Duplicate,
                &name,
                &raw.keyword,
                &raw.text,
                &tags,
            );
            continue;
        }
        if total_count >= MAX_SNIPPETS {
            counts.over_cap = counts.over_cap.saturating_add(1);
            push_preview_snippet(
                preview,
                ImportStatus::OverCap,
                &name,
                &raw.keyword,
                &raw.text,
                &tags,
            );
            continue;
        }
        let (effective_kw, status, needs_conflict_check) = if raw.keyword.is_empty() {
            (String::new(), ImportStatus::New, false)
        } else if check_keyword_field(&raw.keyword).is_err() || check_keyword(&raw.keyword).is_err()
        {
            (String::new(), ImportStatus::WithoutKeyword, false)
        } else {
            (raw.keyword.clone(), ImportStatus::New, true)
        };
        match status {
            ImportStatus::WithoutKeyword => {
                counts.without_keyword = counts.without_keyword.saturating_add(1);
            }
            _ => {
                counts.added = counts.added.saturating_add(1);
            }
        }
        seen.insert(triple);
        total_count += 1;
        let preview_idx = (preview.len() < MAX_PREVIEW_ITEMS).then_some(preview.len());
        push_preview_snippet(preview, status, &name, &effective_kw, &raw.text, &tags);
        let out_idx = out.len();
        out.push((name, effective_kw, raw.text, tags));
        if needs_conflict_check {
            pending_kw_check.push((out_idx, preview_idx));
        }
    }

    if !pending_kw_check.is_empty() {
        let existing_kws: Vec<&str> = existing
            .iter()
            .filter(|s| !s.is_disabled && !s.keyword.is_empty())
            .map(|s| s.keyword.as_str())
            .collect();
        let base = existing_kws.len();
        let set = KeywordSet::build_with_mode(
            existing_kws
                .into_iter()
                .chain(pending_kw_check.iter().map(|&(oi, _)| out[oi].1.as_str())),
            expansion_mode,
        );
        for (offset, &(out_idx, preview_idx)) in pending_kw_check.iter().enumerate() {
            if !set.is_enabled(base + offset) {
                out[out_idx].1.clear();
                counts.added = counts.added.saturating_sub(1);
                counts.without_keyword = counts.without_keyword.saturating_add(1);
                if let Some(pi) = preview_idx {
                    preview[pi].status = ImportStatus::WithoutKeyword;
                    preview[pi].keyword.clear();
                }
            }
        }
    }
}

fn resolve_quicklinks(
    candidates: Vec<sources::RawQuicklink>,
    existing: &[Quicklink],
    counts: &mut ImportCounts,
    preview: &mut Vec<ImportItem>,
    out: &mut Vec<(String, String, String, String)>,
) {
    let mut seen: HashSet<(String, String)> = existing
        .iter()
        .map(|q| (q.name.clone(), q.url_template.clone()))
        .collect();
    let mut total_count = existing.len();

    for raw in candidates {
        counts.options_ignored = counts.options_ignored.saturating_add(raw.options_ignored);
        let Ok(name_ref) = user_items::check_name(&raw.name, "quicklink name") else {
            counts.invalid = counts.invalid.saturating_add(1);
            push_preview_quicklink(preview, ImportStatus::Invalid, &raw.name, &raw.link, "");
            continue;
        };
        let name = name_ref.to_owned();
        if check_link(&raw.link).is_err() {
            counts.invalid = counts.invalid.saturating_add(1);
            push_preview_quicklink(preview, ImportStatus::Invalid, &name, &raw.link, "");
            continue;
        }
        let Ok(tags) = normalize_tag_list(raw.tags.iter().map(String::as_str), "quicklink tags")
        else {
            counts.invalid = counts.invalid.saturating_add(1);
            push_preview_quicklink(preview, ImportStatus::Invalid, &name, &raw.link, "");
            continue;
        };
        let pair = (name.clone(), raw.link.clone());
        if seen.contains(&pair) {
            counts.duplicates = counts.duplicates.saturating_add(1);
            push_preview_quicklink(preview, ImportStatus::Duplicate, &name, &raw.link, &tags);
            continue;
        }
        if total_count >= MAX_QUICKLINKS {
            counts.over_cap = counts.over_cap.saturating_add(1);
            push_preview_quicklink(preview, ImportStatus::OverCap, &name, &raw.link, &tags);
            continue;
        }
        seen.insert(pair);
        total_count += 1;
        counts.added = counts.added.saturating_add(1);
        push_preview_quicklink(preview, ImportStatus::New, &name, &raw.link, &tags);
        out.push((name, raw.link, raw.open_with, tags));
    }
}

fn first_line_preview(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let cut = line
        .char_indices()
        .nth(PREVIEW_CHARS)
        .map_or(line.len(), |(i, _)| i);
    line[..cut].to_owned()
}

fn push_preview_snippet(
    preview: &mut Vec<ImportItem>,
    status: ImportStatus,
    name: &str,
    keyword: &str,
    text: &str,
    tags: &str,
) {
    if preview.len() >= MAX_PREVIEW_ITEMS {
        return;
    }
    preview.push(ImportItem {
        kind: RecordKind::Snippet,
        status,
        name: name.to_owned(),
        keyword: keyword.to_owned(),
        preview: first_line_preview(text),
        link: String::new(),
        tags: tags.to_owned(),
    });
}

fn push_preview_quicklink(
    preview: &mut Vec<ImportItem>,
    status: ImportStatus,
    name: &str,
    link: &str,
    tags: &str,
) {
    if preview.len() >= MAX_PREVIEW_ITEMS {
        return;
    }
    preview.push(ImportItem {
        kind: RecordKind::Quicklink,
        status,
        name: name.to_owned(),
        keyword: String::new(),
        preview: String::new(),
        link: link.to_owned(),
        tags: tags.to_owned(),
    });
}
