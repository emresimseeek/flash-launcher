//! Per-plugin approval records stored at `<data>/plugins/state/<id_>/approved.json`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::Error;

/// Maximum byte size of `approved.json` (64 KiB manifest plus up to 64 script summaries).
pub const APPROVAL_RECORD_BYTES: usize = 128 * 1024;

/// Current on-disk format number of `approved.json`.
pub const APPROVAL_FORMAT: u32 = 1;

/// One script command summary saved in an approval record for diffing on re-approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedScript {
    /// Script file name inside the folder.
    pub file: String,
    /// Display title from `@flash.title`.
    pub title: String,
    /// Optional keyword.
    #[serde(default)]
    pub keyword: String,
    /// Optional argument placeholder.
    #[serde(default)]
    pub argument: String,
}

/// Recorded git provenance for a plugin installed from an `https://` git URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSource {
    /// The `https://` URL.
    pub url: String,
    /// Pinned 40- or 64-hex commit object id.
    pub commit: String,
}

/// Persisted snapshot of what the user approved when installing or updating a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    /// Always `1`.
    pub format: u32,
    /// Pinned `blake3:<64 hex>` folder hash.
    pub hash: String,
    /// `"local"`, `"scripts"`, or `"box"`.
    pub kind: String,
    /// Exact `plugin.json` text as approved (empty for script folders).
    #[serde(default)]
    pub manifest: String,
    /// Approved script command summaries (empty for non-script plugins).
    #[serde(default)]
    pub scripts: Vec<ApprovedScript>,
    /// Git URL and commit when installed via git; `None` otherwise.
    #[serde(default)]
    pub source: Option<GitSource>,
}

/// Directory `<data>/plugins/state/<id_>` for `plugin_id`.
#[must_use]
pub fn state_dir_for(data_root: &Path, plugin_id: &str) -> PathBuf {
    data_root
        .join("plugins")
        .join("state")
        .join(plugin_id.replace('/', "_"))
}

/// Path `<data>/plugins/state/<id_>/approved.json`.
#[must_use]
pub fn approval_path(data_root: &Path, plugin_id: &str) -> PathBuf {
    state_dir_for(data_root, plugin_id).join("approved.json")
}

/// Reads and parses `approved.json`, returning `None` if absent, oversized, or corrupt.
#[must_use]
pub fn read_approval(data_root: &Path, plugin_id: &str) -> Option<ApprovalRecord> {
    let path = approval_path(data_root, plugin_id);
    let file = File::open(&path).ok()?;
    let mut bytes = Vec::new();
    let cap = u64::try_from(APPROVAL_RECORD_BYTES).unwrap_or(u64::MAX) + 1;
    if file.take(cap).read_to_end(&mut bytes).is_err() || bytes.len() > APPROVAL_RECORD_BYTES {
        warn!(target: "flash::core", "plugin approval record exceeded size limit; treating as absent");
        return None;
    }
    match serde_json::from_slice::<ApprovalRecord>(&bytes) {
        Ok(rec) if rec.format == APPROVAL_FORMAT => Some(rec),
        _ => {
            warn!(target: "flash::core", "plugin approval record could not be parsed; treating as absent");
            None
        }
    }
}

/// Writes `approved.json` atomically via a temporary file and rename.
pub fn write_approval(
    data_root: &Path,
    plugin_id: &str,
    record: &ApprovalRecord,
) -> Result<(), Error> {
    let dir = state_dir_for(data_root, plugin_id);
    fs::create_dir_all(&dir).map_err(|source| Error::Io {
        context: "creating plugin state directory",
        source,
    })?;
    let bytes = serde_json::to_vec_pretty(record).map_err(|e| Error::Internal {
        message: format!("encoding approval record: {e}"),
    })?;
    if bytes.len() > APPROVAL_RECORD_BYTES {
        return Err(Error::InvalidArgument {
            what: "approval record exceeds 128 KiB",
        });
    }
    let tmp = dir.join("approved.json.tmp");
    fs::write(&tmp, bytes).map_err(|source| Error::Io {
        context: "writing plugin approval record",
        source,
    })?;
    fs::rename(&tmp, dir.join("approved.json")).map_err(|source| Error::Io {
        context: "replacing plugin approval record",
        source,
    })?;
    Ok(())
}

/// Deletes `approved.json` for `plugin_id` if present.
pub fn remove_approval(data_root: &Path, plugin_id: &str) {
    let _ = fs::remove_file(approval_path(data_root, plugin_id));
}

/// Deletes approval records under `<data>/plugins/state/` whose folder name is not in
/// `installed_ids`. Called only when every installed manifest has been read.
pub fn sweep_orphan_approvals<S: std::hash::BuildHasher>(
    data_root: &Path,
    installed_ids: &HashSet<String, S>,
) {
    let state_root = data_root.join("plugins").join("state");
    let Ok(entries) = fs::read_dir(&state_root) else {
        return;
    };
    let keep: HashSet<String> = installed_ids
        .iter()
        .map(|id| id.replace('/', "_"))
        .collect();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !keep.contains(name_str) {
            let _ = fs::remove_file(entry.path().join("approved.json"));
        }
    }
}
