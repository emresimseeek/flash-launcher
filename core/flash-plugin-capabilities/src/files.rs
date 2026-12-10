//! Sandboxed per-plugin files area (`<data_dir>/`) with strict path, link, and quota checks.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use flash_plugin_protocol::capability::{FileEntry, FileEntryKind};
use flash_plugin_protocol::limits::{
    CAP_REPLY_BODY_BYTES, CAP_REQUEST_BODY_BYTES, FILES_BYTES, FILES_COUNT,
};

use crate::CapError;
use crate::budget::WriteBudget;
use crate::path::{is_link_or_reparse, resolve_no_links, validate_dir_path, validate_rel_path};
use crate::storage::atomic_write;

/// Per-plugin files store enforcing relative paths, symlink/junction denial, and byte/entry caps.
pub struct FilesStore {
    root: PathBuf,
    cap_bytes: u64,
    cap_count: usize,
    counted: bool,
    used_bytes: u64,
    entry_count: usize,
}

impl FilesStore {
    /// Creates a files store rooted at `root` with production quotas (50 MiB, 1000 entries).
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self::with_caps(root, FILES_BYTES, FILES_COUNT)
    }

    /// Creates a files store with custom quotas (for tests).
    #[must_use]
    pub fn with_caps(root: PathBuf, cap_bytes: u64, cap_count: usize) -> Self {
        FilesStore {
            root,
            cap_bytes,
            cap_count,
            counted: false,
            used_bytes: 0,
            entry_count: 0,
        }
    }

    fn ensure_counted(&mut self) {
        if self.counted {
            return;
        }
        self.counted = true;
        self.used_bytes = 0;
        self.entry_count = 0;
        walk_quota(&self.root, &mut self.used_bytes, &mut self.entry_count);
    }

    /// Reads a file (or byte range when `offset`/`length` is provided) up to `CAP_REPLY_BODY_BYTES`.
    pub fn read(&mut self, rel_path: &str) -> Result<Vec<u8>, CapError> {
        self.read_range(rel_path, None, None)
    }

    /// Reads a file range `[offset, offset + length)` up to `CAP_REPLY_BODY_BYTES`, clamping
    /// `length` to EOF so chunked reads past EOF succeed cleanly.
    pub fn read_range(
        &mut self,
        rel_path: &str,
        offset: Option<u64>,
        length: Option<u64>,
    ) -> Result<Vec<u8>, CapError> {
        self.read_range_capped(rel_path, offset, length, CAP_REPLY_BODY_BYTES as u64, false)
    }

    /// Opens a sandboxed regular file (refusing symlinks/junctions) and returns `(file, len)`.
    pub(crate) fn open_regular_file(&self, rel_path: &str) -> Result<(fs::File, u64), CapError> {
        let parts = validate_rel_path(rel_path)?;
        let path = resolve_no_links(&self.root, &parts)?;
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CapError::not_found("file not found"));
            }
            Err(_) => return Err(CapError::denied("cannot inspect file")),
        };
        if is_link_or_reparse(&meta) || !meta.is_file() {
            return Err(CapError::denied("not a regular file"));
        }
        let file = fs::File::open(&path).map_err(|_| CapError::internal("file open failed"))?;
        Ok((file, meta.len()))
    }

    /// Reads a file range with an explicit byte cap and optional strict-end check (`true` rejects
    /// `offset + length > file_len`).
    pub fn read_range_capped(
        &mut self,
        rel_path: &str,
        offset: Option<u64>,
        length: Option<u64>,
        max_bytes: u64,
        strict_end: bool,
    ) -> Result<Vec<u8>, CapError> {
        let (file, len) = self.open_regular_file(rel_path)?;
        read_file_range_at(&file, len, offset, length, max_bytes, strict_end)
    }

    /// Writes or appends `data` (at most `CAP_REQUEST_BODY_BYTES` per call) to `rel_path`.
    pub fn write(
        &mut self,
        rel_path: &str,
        data: &[u8],
        append: bool,
        budget: &mut WriteBudget,
    ) -> Result<u64, CapError> {
        if data.len() > CAP_REQUEST_BODY_BYTES {
            return Err(CapError::quota("write body exceeds request cap"));
        }
        self.write_inner(rel_path, data, append, budget)
    }

    /// Saves a fetched response body (up to `CAP_REPLY_BODY_BYTES`) directly to `rel_path`.
    pub fn save_bytes(
        &mut self,
        rel_path: &str,
        data: &[u8],
        budget: &mut WriteBudget,
    ) -> Result<u64, CapError> {
        if data.len() > CAP_REPLY_BODY_BYTES {
            return Err(CapError::quota("saved body exceeds reply cap"));
        }
        self.write_inner(rel_path, data, false, budget)
    }

    fn write_inner(
        &mut self,
        rel_path: &str,
        data: &[u8],
        append: bool,
        budget: &mut WriteBudget,
    ) -> Result<u64, CapError> {
        let parts = validate_rel_path(rel_path)?;
        self.ensure_counted();
        let path = resolve_no_links(&self.root, &parts)?;
        let existing_len = match fs::symlink_metadata(&path) {
            Ok(m) => {
                if is_link_or_reparse(&m) || !m.is_file() {
                    return Err(CapError::denied("target is not a regular file"));
                }
                Some(m.len())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(CapError::denied("cannot inspect target")),
        };

        let new_file_len = match (existing_len, append) {
            (Some(old), true) => old.saturating_add(data.len() as u64),
            _ => data.len() as u64,
        };
        let new_total_bytes = match existing_len {
            Some(old) => self
                .used_bytes
                .saturating_sub(old)
                .saturating_add(new_file_len),
            None => self.used_bytes.saturating_add(new_file_len),
        };
        let new_file = usize::from(existing_len.is_none());
        let new_dirs = missing_dir_count(&self.root, &parts);
        let added = new_file.saturating_add(new_dirs);
        let new_count = self.entry_count.saturating_add(added);
        if new_total_bytes > self.cap_bytes {
            return Err(CapError::quota("files byte quota exceeded"));
        }
        // Only a write that adds entries is held to the count, so a folder already over it (an
        // older tree recounted with its folders) can still overwrite the files it has.
        if added > 0 && new_count > self.cap_count {
            return Err(CapError::quota("files entry quota exceeded"));
        }
        budget.try_charge(data.len() as u64)?;

        let parent = path
            .parent()
            .ok_or_else(|| CapError::denied("invalid target parent"))?;
        fs::create_dir_all(parent)
            .map_err(|_| CapError::internal("cannot create parent folder"))?;
        // The folders stay even when the file write below fails, so they are counted now.
        self.entry_count = self.entry_count.saturating_add(new_dirs);

        if append {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(|_| CapError::internal("file open failed"))?;
            file.write_all(data)
                .map_err(|_| CapError::internal("file append failed"))?;
        } else {
            let file_name = parts.last().copied().unwrap_or("file");
            let tmp_name = format!(".{file_name}.flash.tmp");
            atomic_write(parent, &tmp_name, &path, data)?;
        }

        self.used_bytes = new_total_bytes;
        self.entry_count = self.entry_count.saturating_add(new_file);
        Ok(new_file_len)
    }

    /// Deletes a regular file inside the plugin's folder and the parent folders it leaves empty.
    pub fn delete(&mut self, rel_path: &str) -> Result<(), CapError> {
        let parts = validate_rel_path(rel_path)?;
        self.ensure_counted();
        let path = resolve_no_links(&self.root, &parts)?;
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CapError::not_found("file not found"));
            }
            Err(_) => return Err(CapError::denied("cannot inspect file")),
        };
        if is_link_or_reparse(&meta) || !meta.is_file() {
            return Err(CapError::denied("target is not a regular file"));
        }
        fs::remove_file(&path).map_err(|_| CapError::internal("delete failed"))?;
        self.used_bytes = self.used_bytes.saturating_sub(meta.len());
        let pruned = prune_empty_parents(&self.root, &parts);
        self.entry_count = self.entry_count.saturating_sub(1).saturating_sub(pruned);
        Ok(())
    }

    /// Lists entries in `dir` (up to `FILES_COUNT`, sorted by name).
    pub fn list(&mut self, dir: Option<&str>) -> Result<Vec<FileEntry>, CapError> {
        let parts = validate_dir_path(dir)?;
        let path = resolve_no_links(&self.root, &parts)?;
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if parts.is_empty() {
                    return Ok(Vec::new());
                }
                return Err(CapError::not_found("folder not found"));
            }
            Err(_) => return Err(CapError::denied("cannot inspect folder")),
        };
        if is_link_or_reparse(&meta) || !meta.is_dir() {
            return Err(CapError::denied("not a directory"));
        }
        let read_dir = fs::read_dir(&path).map_err(|_| CapError::internal("read_dir failed"))?;
        let mut entries = Vec::new();
        for entry in read_dir.flatten() {
            if entries.len() >= self.cap_count {
                break;
            }
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Ok(em) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if is_link_or_reparse(&em) {
                continue;
            }
            let (kind, size) = if em.is_dir() {
                (FileEntryKind::Dir, 0)
            } else if em.is_file() {
                (FileEntryKind::File, em.len())
            } else {
                continue;
            };
            entries.push(FileEntry { name, kind, size });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }
}

/// Positionally reads `[offset, offset + length)` from an open regular `file` without
/// mutating its kernel seek cursor, enforcing `max_bytes` and optional `strict_end`.
pub fn read_file_range_at(
    file: &fs::File,
    file_len: u64,
    offset: Option<u64>,
    length: Option<u64>,
    max_bytes: u64,
    strict_end: bool,
) -> Result<Vec<u8>, CapError> {
    let start = offset.unwrap_or(0);
    if start > file_len {
        return Err(CapError::invalid_params("offset past end of file"));
    }
    let avail = file_len - start;
    let to_read = match length {
        Some(len) if strict_end && len > avail => {
            return Err(CapError::invalid_params("range past end of file"));
        }
        Some(len) => len.min(avail),
        None => avail,
    };
    if to_read > max_bytes {
        return Err(CapError::quota("file read exceeds body cap"));
    }
    let cap =
        usize::try_from(to_read).map_err(|_| CapError::quota("file read exceeds body cap"))?;
    let mut buf = vec![0u8; cap];
    read_exact_positional(file, start, &mut buf)?;
    Ok(buf)
}

#[cfg(unix)]
pub(crate) fn read_exact_positional(
    file: &fs::File,
    offset: u64,
    buf: &mut [u8],
) -> Result<(), CapError> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(buf, offset)
        .map_err(|_| CapError::internal("file read failed"))
}

#[cfg(windows)]
pub(crate) fn read_exact_positional(
    file: &fs::File,
    mut offset: u64,
    mut buf: &mut [u8],
) -> Result<(), CapError> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file
            .seek_read(buf, offset)
            .map_err(|_| CapError::internal("file read failed"))?;
        if n == 0 {
            return Err(CapError::internal("unexpected EOF"));
        }
        offset = offset.saturating_add(n as u64);
        buf = &mut buf[n..];
    }
    Ok(())
}

/// Folders a write to `parts` would create below `root`, each one an entry against the count
/// cap: without that, nested writes and deletes would leave unbounded empty folders behind.
fn missing_dir_count(root: &Path, parts: &[&str]) -> usize {
    let Some((_, dirs)) = parts.split_last() else {
        return 0;
    };
    let mut current = root.to_path_buf();
    for (depth, part) in dirs.iter().enumerate() {
        current.push(part);
        if fs::symlink_metadata(&current).is_err() {
            return dirs.len() - depth;
        }
    }
    0
}

/// Removes the folders the deleted file at `parts` leaves empty, deepest first and never `root`,
/// and returns how many went, since a plugin has no other way to remove a folder it caused.
fn prune_empty_parents(root: &Path, parts: &[&str]) -> usize {
    let Some((_, dirs)) = parts.split_last() else {
        return 0;
    };
    let mut pruned = 0;
    for depth in (1..=dirs.len()).rev() {
        let dir = dirs[..depth]
            .iter()
            .fold(root.to_path_buf(), |path, part| path.join(part));
        if fs::remove_dir(&dir).is_err() {
            break;
        }
        pruned += 1;
    }
    pruned
}

fn walk_quota(dir: &Path, bytes: &mut u64, count: &mut usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_link_or_reparse(&meta) {
            continue;
        }
        if meta.is_dir() {
            *count = count.saturating_add(1);
            walk_quota(&p, bytes, count);
        } else if meta.is_file() {
            *bytes = bytes.saturating_add(meta.len());
            *count = count.saturating_add(1);
        }
    }
}
