//! Exporting snippets and quicklinks in Raycast-shaped JSON, and full Flash backup JSON.

use serde::{Deserialize, Serialize};

use crate::clock::civil_date;

use crate::error::Error;
use crate::import::MAX_IMPORT_BYTES;
use crate::plugins::quicklinks::Quicklink;
use crate::plugins::snippets::Snippet;

/// Format version of Flash backup documents.
pub const BACKUP_FORMAT: &str = "flash-backup";
/// Current backup schema version.
pub const BACKUP_VERSION: u32 = 1;

/// Which export `flash_export` produces. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// Raycast-shaped snippets JSON array (`name`, `text`, optional `keyword`).
    SnippetsJson = 1,
    /// Raycast-shaped quicklinks JSON array (`name`, `link`, optional `openWith`).
    QuicklinksJson = 2,
    /// Full Flash backup JSON (config.toml, snippets, quicklinks, seed marks).
    Backup = 3,
}

impl ExportKind {
    /// The export kind with this ABI number, if valid.
    #[must_use]
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Self::SnippetsJson),
            2 => Some(Self::QuicklinksJson),
            3 => Some(Self::Backup),
            _ => None,
        }
    }
}

/// Output of `Core::export`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedFile {
    /// UTF-8 JSON bytes with two-space indentation and LF line breaks.
    pub bytes: String,
    /// Suggested file name for the OS save panel.
    pub file_name: String,
}

#[derive(Serialize)]
struct RaycastSnippetExport<'a> {
    name: &'a str,
    text: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    keyword: &'a str,
}

#[derive(Serialize)]
struct RaycastQuicklinkExport<'a> {
    name: &'a str,
    link: &'a str,
    #[serde(rename = "openWith", skip_serializing_if = "str::is_empty")]
    open_with: &'a str,
}

/// One snippet entry inside a Flash backup document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupSnippet {
    /// Original database id.
    pub id: i64,
    /// Display name.
    pub name: String,
    /// Trigger keyword; empty when keyword-less.
    #[serde(default)]
    pub keyword: String,
    /// Expansion text.
    pub text: String,
    /// Tag labels.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// One quicklink entry inside a Flash backup document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupQuicklink {
    /// Original database id.
    pub id: i64,
    /// Display name.
    pub name: String,
    /// URL or path template.
    pub link: String,
    /// Stable id of the Open With app; empty for default.
    #[serde(rename = "openWith", default)]
    pub open_with: String,
    /// Tag labels.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Where a web quicklink opens (`0` = default browser, `1` = Flash web panel).
    #[serde(rename = "opensIn", default, skip_serializing_if = "is_zero_u32")]
    pub opens_in: u32,
    /// Prefer focusing an existing matching browser tab before opening a new tab.
    #[serde(
        rename = "preferExistingTab",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub prefer_existing_tab: bool,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes &u32"
)]
fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// Full Flash backup JSON document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupDocument {
    /// Always `"flash-backup"`.
    pub format: String,
    /// Schema version (1).
    pub version: u32,
    /// `"macos"` or `"windows"`.
    pub os: String,
    /// Flash version string.
    pub app_version: String,
    /// Creation time in Unix milliseconds on the core clock.
    pub created_ms: i64,
    /// Raw `config.toml` contents as on disk.
    pub config_toml: String,
    /// All snippets in id order.
    #[serde(default)]
    pub snippets: Vec<BackupSnippet>,
    /// All quicklinks in id order.
    #[serde(default)]
    pub quicklinks: Vec<BackupQuicklink>,
    /// Seed marks already applied (`quicklink_seed` names).
    #[serde(default)]
    pub quicklink_seeds: Vec<String>,
}

/// The current OS tag written into backups.
#[must_use]
pub const fn current_os_tag() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else {
        "macos"
    }
}

/// Exports snippets in Raycast-shaped JSON (no `tags` member).
pub fn export_snippets_json(snippets: &[Snippet]) -> Result<ExportedFile, Error> {
    let rows: Vec<RaycastSnippetExport<'_>> = snippets
        .iter()
        .map(|s| RaycastSnippetExport {
            name: &s.name,
            text: &s.text,
            keyword: &s.keyword,
        })
        .collect();
    let bytes = to_pretty_json(&rows)?;
    Ok(ExportedFile {
        bytes,
        file_name: "Flash Snippets.json".to_owned(),
    })
}

/// Exports quicklinks in Raycast-shaped JSON (no `tags` member).
pub fn export_quicklinks_json(quicklinks: &[Quicklink]) -> Result<ExportedFile, Error> {
    let rows: Vec<RaycastQuicklinkExport<'_>> = quicklinks
        .iter()
        .map(|q| RaycastQuicklinkExport {
            name: &q.name,
            link: &q.url_template,
            open_with: &q.open_with,
        })
        .collect();
    let bytes = to_pretty_json(&rows)?;
    Ok(ExportedFile {
        bytes,
        file_name: "Flash Quicklinks.json".to_owned(),
    })
}

/// Exports a full Flash backup document, refusing any backup larger than [`MAX_IMPORT_BYTES`].
pub fn export_backup(
    now_ms: i64,
    config_toml: String,
    snippets: &[Snippet],
    quicklinks: &[Quicklink],
    quicklink_seeds: Vec<String>,
) -> Result<ExportedFile, Error> {
    let doc = BackupDocument {
        format: BACKUP_FORMAT.to_owned(),
        version: BACKUP_VERSION,
        os: current_os_tag().to_owned(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        created_ms: now_ms,
        config_toml,
        snippets: snippets
            .iter()
            .map(|s| BackupSnippet {
                id: s.id,
                name: s.name.clone(),
                keyword: s.keyword.clone(),
                text: s.text.clone(),
                tags: split_tags(&s.tags),
            })
            .collect(),
        quicklinks: quicklinks
            .iter()
            .map(|q| BackupQuicklink {
                id: q.id,
                name: q.name.clone(),
                link: q.url_template.clone(),
                open_with: q.open_with.clone(),
                tags: split_tags(&q.tags),
                opens_in: q.opens_in,
                prefer_existing_tab: q.prefer_existing_tab,
            })
            .collect(),
        quicklink_seeds,
    };
    let bytes = to_pretty_json(&doc)?;
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(Error::InvalidArgument {
            what: "backup too large",
        });
    }
    let date = utc_date_stamp(now_ms);
    Ok(ExportedFile {
        bytes,
        file_name: format!("Flash Backup {date}.json"),
    })
}

fn split_tags(stored: &str) -> Vec<String> {
    if stored.is_empty() {
        return Vec::new();
    }
    stored
        .split('\n')
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

fn to_pretty_json<T: Serialize>(value: &T) -> Result<String, Error> {
    let mut s = serde_json::to_string_pretty(value).map_err(|_| Error::Internal {
        message: "json export serialization failed".to_owned(),
    })?;
    s.push('\n');
    Ok(s)
}

/// Formats `now_ms` as `YYYY-MM-DD` in UTC for backup filenames.
#[must_use]
pub(crate) fn utc_date_stamp(now_ms: i64) -> String {
    let d = civil_date(now_ms);
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

/// Formats `now_ms` as `YYYYMMDD-HHMMSS-mmm` in UTC for safety-backup filenames.
#[must_use]
pub(crate) fn utc_file_stamp(now_ms: i64) -> String {
    let d = civil_date(now_ms);
    let ms_in_day = now_ms.rem_euclid(crate::clock::MS_PER_DAY);
    let secs_in_day = ms_in_day / 1000;
    let ms = ms_in_day % 1000;
    let hour = secs_in_day / 3600;
    let minute = (secs_in_day % 3600) / 60;
    let second = secs_in_day % 60;
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
        d.year, d.month, d.day, hour, minute, second, ms
    )
}
