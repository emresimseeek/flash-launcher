//! Store plugin source bundle decoding, caching, file ordering, and UTF-8 text rendering.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use flash_types::bundle::{BundleCaps, BundleKind, decode};

use crate::abi::StoreLineKind;
use crate::lists_plugin::StoreDetailLine;
use crate::store::state::blobs_dir;

/// Maximum combined size of cached source and listing blobs in `<data>/store/blobs/` (50 MiB).
pub const STORE_BLOB_CACHE_BYTES: u64 = 50 * 1024 * 1024;
/// Maximum UTF-8 bytes displayed for a single source file (512 KiB).
pub const STORE_SOURCE_SHOWN_BYTES: usize = 512 * 1024;
/// Maximum bytes copied by "Copy File Text" (256 KiB).
pub const STORE_SOURCE_COPY_BYTES: usize = 256 * 1024;

/// One decoded file in the Store Source scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFileEntry {
    /// Relative POSIX path inside the bundle (e.g. `src/index.ts`).
    pub path: String,
    /// File name component (e.g. `index.ts`).
    pub name: String,
    /// Parent folder component (e.g. `src`), empty at root.
    pub folder: String,
    /// Raw file bytes.
    pub bytes: Vec<u8>,
}

impl SourceFileEntry {
    /// Human-readable byte size label for the row accessory.
    #[must_use]
    pub fn size_label(&self) -> String {
        format_bytes(self.bytes.len())
    }

    /// Builds the detail lines for this file (`Code` for UTF-8, `Note` for binary or truncation).
    #[must_use]
    pub fn detail_lines(&self) -> Vec<StoreDetailLine> {
        let Ok(text) = std::str::from_utf8(&self.bytes) else {
            return vec![StoreDetailLine {
                kind: StoreLineKind::Note,
                flags: 0,
                text: format!("Binary file, {}", self.size_label()),
            }];
        };
        if text.len() <= STORE_SOURCE_SHOWN_BYTES {
            return vec![StoreDetailLine {
                kind: StoreLineKind::Code,
                flags: 0,
                text: text.to_owned(),
            }];
        }
        let mut end = STORE_SOURCE_SHOWN_BYTES;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        vec![
            StoreDetailLine {
                kind: StoreLineKind::Code,
                flags: 0,
                text: text[..end].to_owned(),
            },
            StoreDetailLine {
                kind: StoreLineKind::Note,
                flags: 0,
                text: "Showing the first 512 KB".to_owned(),
            },
        ]
    }
}

/// Decodes a verified source bundle and sorts files (`plugin.json`, `README.md`, then sorted).
pub fn decode_source_bundle(bytes: &[u8]) -> Result<Vec<SourceFileEntry>, &'static str> {
    let decoded = decode(bytes, BundleCaps::DEFAULT).map_err(|_| "This source can't be shown")?;
    if decoded.kind != BundleKind::Source {
        return Err("This source can't be shown");
    }
    let mut files: Vec<SourceFileEntry> = decoded
        .files
        .into_iter()
        .map(|entry| {
            let (folder, name) = match entry.path.rsplit_once('/') {
                Some((dir, file)) => (dir.to_owned(), file.to_owned()),
                None => (String::new(), entry.path.to_owned()),
            };
            SourceFileEntry {
                path: entry.path.to_owned(),
                name,
                folder,
                bytes: entry.bytes.to_vec(),
            }
        })
        .collect();
    files.sort_by(|a, b| file_order_key(&a.path).cmp(&file_order_key(&b.path)));
    Ok(files)
}

fn file_order_key(path: &str) -> (u8, &str) {
    if path == "plugin.json" {
        (0, path)
    } else if path.eq_ignore_ascii_case("README.md") {
        (1, path)
    } else {
        (2, path)
    }
}

/// Reads a cached blob from `<data>/store/blobs/<sha256>` and re-verifies its SHA-256 digest.
#[must_use]
pub fn read_cached_blob(data_dir: &Path, sha256: &str) -> Option<Vec<u8>> {
    if !crate::store::fetch::is_valid_sha256_hex(sha256) {
        return None;
    }
    let path = blobs_dir(data_dir).join(sha256);
    let bytes = fs::read(&path).ok()?;
    if crate::store::fetch::sha256_hex(&bytes) != sha256 {
        let _ = fs::remove_file(&path);
        return None;
    }
    Some(bytes)
}

/// Writes a verified blob to `<data>/store/blobs/<sha256>` atomically and enforces the 50 MiB cap.
pub fn write_cached_blob(data_dir: &Path, sha256: &str, bytes: &[u8]) {
    if !crate::store::fetch::is_valid_sha256_hex(sha256) {
        return;
    }
    let dir = blobs_dir(data_dir);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let tmp = dir.join(format!("{sha256}.tmp"));
    let target = dir.join(sha256);
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, &target);
    }
    prune_blob_cache(&dir, STORE_BLOB_CACHE_BYTES);
}

fn prune_blob_cache(dir: &Path, cap_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<(std::path::PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            let size = meta.len();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total = total.saturating_add(size);
            items.push((path, size, modified));
        }
    }
    if total <= cap_bytes {
        return;
    }
    items.sort_by_key(|(_, _, modified)| *modified);
    for (path, size, _) in items {
        if total <= cap_bytes {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// Formats a byte count into a short human-readable string (`42 B`, `4 KB`, `1.2 MB`).
#[must_use]
pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        let tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}
