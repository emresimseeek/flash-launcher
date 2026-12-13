//! Backup validation, safety-copy rotation, and atomic restore.

use std::path::Path;

use flash_store::{QuicklinkRow, SnippetRow};

use crate::abi::MAX_APP_STRING_BYTES;
use crate::error::Error;
use crate::export::{
    BACKUP_FORMAT, BACKUP_VERSION, BackupDocument, current_os_tag, utc_file_stamp,
};
use crate::import::MAX_IMPORT_BYTES;
use crate::plugins::quicklinks::{MAX_QUICKLINKS, check_opens_in};
use crate::plugins::quicklinks_link::check_link;
use crate::plugins::snippets::{MAX_SNIPPETS, check_keyword_field, check_text};
use crate::plugins::user_items;
use crate::tags::normalize_tag_list;

/// Number of pre-restore safety copies retained in `<data_dir>/backups/`.
pub const MAX_SAFETY_BACKUPS: usize = 5;

const BACKUPS_SUBDIR: &str = "backups";
const SAFETY_PREFIX: &str = "before-restore-";

/// Validated backup rows ready to be written on a same-OS restore.
pub(crate) struct ValidatedBackup {
    pub(crate) doc: BackupDocument,
    pub(crate) snippets: Vec<SnippetRow>,
    pub(crate) quicklinks: Vec<QuicklinkRow>,
    pub(crate) is_same_os: bool,
}

/// Parses and validates a backup JSON payload before any disk or store mutation.
pub(crate) fn parse_and_validate_backup(bytes: &[u8]) -> Result<ValidatedBackup, Error> {
    if bytes.is_empty() || bytes.len() > MAX_IMPORT_BYTES {
        return Err(Error::InvalidArgument {
            what: "backup size",
        });
    }
    let doc: BackupDocument =
        serde_json::from_slice(bytes).map_err(|_| Error::InvalidArgument {
            what: "backup json",
        })?;
    if doc.format != BACKUP_FORMAT {
        return Err(Error::InvalidArgument {
            what: "backup format",
        });
    }
    if doc.version > BACKUP_VERSION {
        return Err(Error::InvalidArgument {
            what: "backup from a newer Flash",
        });
    }
    if doc.version != BACKUP_VERSION {
        return Err(Error::InvalidArgument {
            what: "backup version",
        });
    }
    if !matches!(doc.os.as_str(), "macos" | "windows") {
        return Err(Error::InvalidArgument { what: "backup os" });
    }
    let is_same_os = doc.os == current_os_tag();
    if !is_same_os {
        return Ok(ValidatedBackup {
            doc,
            snippets: Vec::new(),
            quicklinks: Vec::new(),
            is_same_os: false,
        });
    }
    if doc.snippets.len() > MAX_SNIPPETS {
        return Err(Error::InvalidArgument {
            what: "too many snippets",
        });
    }
    if doc.quicklinks.len() > MAX_QUICKLINKS {
        return Err(Error::InvalidArgument {
            what: "too many quicklinks",
        });
    }
    let mut snippets = Vec::with_capacity(doc.snippets.len());
    let mut seen_sids = std::collections::HashSet::with_capacity(doc.snippets.len());
    for s in &doc.snippets {
        if s.id <= 0 || !seen_sids.insert(s.id) {
            return Err(Error::InvalidArgument {
                what: "backup snippet id",
            });
        }
        let name = user_items::check_name(&s.name, "snippet name")?;
        if !s.keyword.is_empty() {
            check_keyword_field(&s.keyword)?;
        }
        check_text(&s.text)?;
        let tags = normalize_tag_list(s.tags.iter().map(String::as_str), "snippet tags")?;
        snippets.push(SnippetRow {
            id: s.id,
            name: name.to_owned(),
            keyword: s.keyword.clone(),
            text: s.text.clone(),
            tags,
            sync_id: None,
        });
    }
    let quicklinks = validate_backup_quicklinks(&doc.quicklinks)?;
    Ok(ValidatedBackup {
        doc,
        snippets,
        quicklinks,
        is_same_os: true,
    })
}

fn validate_backup_quicklinks(
    items: &[crate::export::BackupQuicklink],
) -> Result<Vec<QuicklinkRow>, Error> {
    let mut quicklinks = Vec::with_capacity(items.len());
    let mut seen_ids = std::collections::HashSet::with_capacity(items.len());
    for q in items {
        if q.id <= 0 || !seen_ids.insert(q.id) {
            return Err(Error::InvalidArgument {
                what: "backup quicklink id",
            });
        }
        let name = user_items::check_name(&q.name, "quicklink name")?;
        check_link(&q.link)?;
        if q.open_with.len() > MAX_APP_STRING_BYTES || q.open_with.chars().any(char::is_control) {
            return Err(Error::InvalidArgument {
                what: "quicklink open_with",
            });
        }
        check_opens_in(q.opens_in, &q.link, &q.open_with)?;
        let tags = normalize_tag_list(q.tags.iter().map(String::as_str), "quicklink tags")?;
        quicklinks.push(QuicklinkRow {
            id: q.id,
            name: name.to_owned(),
            url_template: q.link.clone(),
            open_with: q.open_with.clone(),
            tags,
            sync_id: None,
            opens_in: q.opens_in,
            prefer_existing_tab: q.prefer_existing_tab,
        });
    }
    Ok(quicklinks)
}

/// Writes `json` as `<data_dir>/backups/before-restore-<UTC>.json` and prunes older copies beyond
/// [`MAX_SAFETY_BACKUPS`].
pub(crate) fn write_safety_backup(data_dir: &Path, now_ms: i64, json: &str) -> Result<(), Error> {
    let dir = data_dir.join(BACKUPS_SUBDIR);
    std::fs::create_dir_all(&dir).map_err(|source| Error::Io {
        context: "creating backups directory",
        source,
    })?;
    let stamp = utc_file_stamp(now_ms);
    let mut path = dir.join(format!("{SAFETY_PREFIX}{stamp}.json"));
    if path.exists() {
        for n in 1_u32..1000 {
            let candidate = dir.join(format!("{SAFETY_PREFIX}{stamp}-{n}.json"));
            if !candidate.exists() {
                path = candidate;
                break;
            }
        }
    }
    std::fs::write(&path, json).map_err(|source| Error::Io {
        context: "writing safety backup",
        source,
    })?;
    prune_safety_backups(&dir);
    Ok(())
}

fn prune_safety_backups(dir: &Path) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<String> = read
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            (name.starts_with(SAFETY_PREFIX)
                && Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json")))
            .then_some(name)
        })
        .collect();
    files.sort();
    while files.len() > MAX_SAFETY_BACKUPS {
        let oldest = files.remove(0);
        let _ = std::fs::remove_file(dir.join(oldest));
    }
}
