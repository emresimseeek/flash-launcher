//! Pure-Rust stored ZIP archive writer with zero external crate dependencies.
//!
//! Produces standard ZIP32 archives using compression method 0 (`STORE`) with IEEE 802.3 CRC-32,
//! UTF-8 filename flags (`0x0800`), streaming 64 KiB file reads, atomic temp-file writes, and
//! strict safety bounds (symlink skip, macOS `SF_DATALESS` skip, depth/entry/byte caps).

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::buffer_state::{is_dataless, is_protected_system_path};

/// Local file header signature (`PK\x03\x04`).
const SIG_LOCAL_FILE: u32 = 0x0403_4b50;
/// Central directory file header signature (`PK\x01\x02`).
const SIG_CENTRAL_DIR: u32 = 0x0201_4b50;
/// End of central directory signature (`PK\x05\x06`).
const SIG_EOCD: u32 = 0x0605_4b50;
/// General purpose bit flag 11: filenames are UTF-8 encoded.
const FLAG_UTF8: u16 = 0x0800;
/// ZIP specification version field (encoded as 20).
const VERSION_20: u16 = 20;
/// Maximum directory recursion depth when archiving folders.
const MAX_ZIP_DEPTH: usize = 32;
/// Maximum archive entries to prevent runaway walks.
const MAX_ZIP_ENTRIES: usize = 10_000;
/// Maximum total uncompressed archive payload (2 GiB; comfortably within ZIP32 4 GiB limits).
const MAX_ZIP_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Streaming read chunk size.
const COPY_BUF_BYTES: usize = 64 * 1024;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Summary of a successfully written ZIP archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSummary {
    /// Final `.zip` path on disk.
    pub path: PathBuf,
    /// Number of file/directory entries written into the archive.
    pub entries: usize,
    /// Number of skipped paths (missing, symlinks, dataless, or protected).
    pub skipped: usize,
}

/// Errors returned while building a `.zip` archive.
#[derive(Debug)]
pub enum ZipError {
    /// No archivable files or directories remained after safety filtering.
    NoArchivableItems,
    /// Destination directory could not be determined or was protected.
    InvalidDestination,
    /// Archive exceeded safety entry or byte limits.
    LimitExceeded(&'static str),
    /// Underlying filesystem error.
    Io(io::Error),
}

impl std::fmt::Display for ZipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoArchivableItems => f.write_str("no local files available to archive"),
            Self::InvalidDestination => f.write_str("cannot write archive in that folder"),
            Self::LimitExceeded(what) => write!(f, "archive limit exceeded ({what})"),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl From<io::Error> for ZipError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

struct CentralEntry {
    name: String,
    crc32: u32,
    size: u32,
    local_offset: u32,
    external_attr: u32,
}

struct ArchiveEntrySpec {
    zip_name: String,
    source: Option<PathBuf>,
    size: u64,
}

/// Creates a `.zip` archive containing `items`, placed beside the first item (or inside
/// `dest_dir` when explicitly provided).
///
/// # Errors
/// Returns [`ZipError`] if no local files can be archived, safety limits are exceeded, or an I/O
/// error occurs. Any temporary file is cleaned up on failure.
pub fn create_zip_archive(
    items: &[PathBuf],
    dest_dir: Option<&Path>,
) -> Result<ArchiveSummary, ZipError> {
    flash_index::qos::with_materialization_off(|| create_zip_archive_inner(items, dest_dir))
}

fn create_zip_archive_inner(
    items: &[PathBuf],
    dest_dir: Option<&Path>,
) -> Result<ArchiveSummary, ZipError> {
    let target_dir = match dest_dir {
        Some(dir) => dir.to_path_buf(),
        None => items
            .iter()
            .find_map(|p| p.parent().map(Path::to_path_buf))
            .ok_or(ZipError::InvalidDestination)?,
    };
    if is_protected_system_path(&target_dir) || !target_dir.is_dir() {
        return Err(ZipError::InvalidDestination);
    }

    let mut specs = Vec::new();
    let mut skipped = 0_usize;
    let mut total_bytes = 0_u64;
    let mut used_top_names: Vec<String> = Vec::new();

    for item in items {
        if is_protected_system_path(item) {
            skipped += 1;
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(item) else {
            skipped += 1;
            continue;
        };
        if meta.file_type().is_symlink() || is_dataless(&meta) {
            skipped += 1;
            continue;
        }
        let base_name = item
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "item".to_owned());
        let top_name = unique_zip_root_name(&base_name, &mut used_top_names);
        if meta.is_file() {
            total_bytes = total_bytes
                .checked_add(meta.len())
                .ok_or(ZipError::LimitExceeded("size"))?;
            if total_bytes > MAX_ZIP_BYTES {
                return Err(ZipError::LimitExceeded("2 GiB cap"));
            }
            push_spec(
                &mut specs,
                ArchiveEntrySpec {
                    zip_name: top_name,
                    source: Some(item.clone()),
                    size: meta.len(),
                },
            )?;
        } else if meta.is_dir() {
            collect_dir_entries(
                item,
                &top_name,
                0,
                &mut specs,
                &mut skipped,
                &mut total_bytes,
            )?;
        } else {
            skipped += 1;
        }
    }

    if specs.is_empty() {
        return Err(ZipError::NoArchivableItems);
    }

    let final_path = unique_archive_path(&target_dir);
    let temp_path = allocate_temp_zip_path(&target_dir);
    let write_res = write_zip_file(&temp_path, &specs);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temp_path, &final_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(ZipError::Io(err));
    }

    Ok(ArchiveSummary {
        path: final_path,
        entries: specs.len(),
        skipped,
    })
}

fn push_spec(specs: &mut Vec<ArchiveEntrySpec>, spec: ArchiveEntrySpec) -> Result<(), ZipError> {
    if specs.len() >= MAX_ZIP_ENTRIES {
        return Err(ZipError::LimitExceeded("entry count"));
    }
    specs.push(spec);
    Ok(())
}

fn collect_dir_entries(
    dir: &Path,
    prefix: &str,
    depth: usize,
    specs: &mut Vec<ArchiveEntrySpec>,
    skipped: &mut usize,
    total_bytes: &mut u64,
) -> Result<(), ZipError> {
    if depth > MAX_ZIP_DEPTH {
        *skipped += 1;
        return Ok(());
    }
    push_spec(
        specs,
        ArchiveEntrySpec {
            zip_name: format!("{prefix}/"),
            source: None,
            size: 0,
        },
    )?;
    let Ok(read_dir) = fs::read_dir(dir) else {
        *skipped += 1;
        return Ok(());
    };
    let mut children: Vec<PathBuf> = read_dir
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    children.sort();

    for child in children {
        let Ok(meta) = fs::symlink_metadata(&child) else {
            *skipped += 1;
            continue;
        };
        if meta.file_type().is_symlink() || is_dataless(&meta) {
            *skipped += 1;
            continue;
        }
        let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
            *skipped += 1;
            continue;
        };
        let entry_name = format!("{prefix}/{name}");
        if meta.is_file() {
            *total_bytes = total_bytes
                .checked_add(meta.len())
                .ok_or(ZipError::LimitExceeded("size"))?;
            if *total_bytes > MAX_ZIP_BYTES {
                return Err(ZipError::LimitExceeded("2 GiB cap"));
            }
            push_spec(
                specs,
                ArchiveEntrySpec {
                    zip_name: entry_name,
                    source: Some(child),
                    size: meta.len(),
                },
            )?;
        } else if meta.is_dir() {
            collect_dir_entries(&child, &entry_name, depth + 1, specs, skipped, total_bytes)?;
        } else {
            *skipped += 1;
        }
    }
    Ok(())
}

fn write_zip_file(dest: &Path, specs: &[ArchiveEntrySpec]) -> Result<(), ZipError> {
    let file = File::create(dest)?;
    let mut out = BufWriter::new(file);
    let mut offset: u64 = 0;
    let mut central = Vec::with_capacity(specs.len());
    let mut buf = vec![0_u8; COPY_BUF_BYTES];

    for spec in specs {
        let name_bytes = spec.zip_name.as_bytes();
        let name_len =
            u16::try_from(name_bytes.len()).map_err(|_| ZipError::LimitExceeded("name length"))?;
        let local_offset =
            u32::try_from(offset).map_err(|_| ZipError::LimitExceeded("4 GiB offset"))?;

        if let Some(src_path) = &spec.source {
            let (crc, written) = compute_file_crc_and_len(src_path, &mut buf)?;
            let size32 =
                u32::try_from(written).map_err(|_| ZipError::LimitExceeded("4 GiB entry"))?;
            write_local_header(&mut out, name_bytes, name_len, crc, size32)?;
            stream_file_bytes(src_path, &mut out, &mut buf, written)?;
            offset = offset
                .checked_add(30 + u64::from(name_len) + written)
                .ok_or(ZipError::LimitExceeded("4 GiB offset"))?;
            central.push(CentralEntry {
                name: spec.zip_name.clone(),
                crc32: crc,
                size: size32,
                local_offset,
                external_attr: 0o10_0644 << 16,
            });
        } else {
            let _ = spec.size;
            write_local_header(&mut out, name_bytes, name_len, 0, 0)?;
            offset = offset
                .checked_add(30 + u64::from(name_len))
                .ok_or(ZipError::LimitExceeded("4 GiB offset"))?;
            central.push(CentralEntry {
                name: spec.zip_name.clone(),
                crc32: 0,
                size: 0,
                local_offset,
                external_attr: (0o04_0755 << 16) | 0x10,
            });
        }
    }

    let central_start =
        u32::try_from(offset).map_err(|_| ZipError::LimitExceeded("4 GiB offset"))?;
    let mut central_bytes: u64 = 0;
    for entry in &central {
        let name_bytes = entry.name.as_bytes();
        let name_len =
            u16::try_from(name_bytes.len()).map_err(|_| ZipError::LimitExceeded("name length"))?;
        write_central_header(&mut out, entry, name_bytes, name_len)?;
        central_bytes += 46 + u64::from(name_len);
    }

    let central_size =
        u32::try_from(central_bytes).map_err(|_| ZipError::LimitExceeded("central dir"))?;
    let count16 =
        u16::try_from(central.len()).map_err(|_| ZipError::LimitExceeded("entry count"))?;

    out.write_all(&SIG_EOCD.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?;
    out.write_all(&count16.to_le_bytes())?;
    out.write_all(&count16.to_le_bytes())?;
    out.write_all(&central_size.to_le_bytes())?;
    out.write_all(&central_start.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?;
    out.flush()?;
    Ok(())
}

fn write_local_header<W: Write>(
    out: &mut W,
    name_bytes: &[u8],
    name_len: u16,
    crc32: u32,
    size: u32,
) -> io::Result<()> {
    out.write_all(&SIG_LOCAL_FILE.to_le_bytes())?;
    out.write_all(&VERSION_20.to_le_bytes())?;
    out.write_all(&FLAG_UTF8.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?; // STORE
    out.write_all(&0_u16.to_le_bytes())?; // mod time
    out.write_all(&0x0021_u16.to_le_bytes())?; // mod date (1980-01-01)
    out.write_all(&crc32.to_le_bytes())?;
    out.write_all(&size.to_le_bytes())?;
    out.write_all(&size.to_le_bytes())?;
    out.write_all(&name_len.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?; // extra len
    out.write_all(name_bytes)
}

fn write_central_header<W: Write>(
    out: &mut W,
    entry: &CentralEntry,
    name_bytes: &[u8],
    name_len: u16,
) -> io::Result<()> {
    out.write_all(&SIG_CENTRAL_DIR.to_le_bytes())?;
    out.write_all(&((3_u16 << 8) | VERSION_20).to_le_bytes())?; // Unix + 2.0
    out.write_all(&VERSION_20.to_le_bytes())?;
    out.write_all(&FLAG_UTF8.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?; // STORE
    out.write_all(&0_u16.to_le_bytes())?; // mod time
    out.write_all(&0x0021_u16.to_le_bytes())?; // mod date
    out.write_all(&entry.crc32.to_le_bytes())?;
    out.write_all(&entry.size.to_le_bytes())?;
    out.write_all(&entry.size.to_le_bytes())?;
    out.write_all(&name_len.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?; // extra len
    out.write_all(&0_u16.to_le_bytes())?; // comment len
    out.write_all(&0_u16.to_le_bytes())?; // disk start
    out.write_all(&0_u16.to_le_bytes())?; // internal attr
    out.write_all(&entry.external_attr.to_le_bytes())?;
    out.write_all(&entry.local_offset.to_le_bytes())?;
    out.write_all(name_bytes)
}

fn compute_file_crc_and_len(path: &Path, buf: &mut [u8]) -> Result<(u32, u64), ZipError> {
    let mut file = File::open(path)?;
    let mut crc = !0_u32;
    let mut total = 0_u64;
    loop {
        let n = file.read(buf)?;
        if n == 0 {
            break;
        }
        crc = update_crc32(crc, &buf[..n]);
        total = total
            .checked_add(n as u64)
            .ok_or(ZipError::LimitExceeded("size"))?;
    }
    Ok((!crc, total))
}

fn stream_file_bytes<W: Write>(
    path: &Path,
    out: &mut W,
    buf: &mut [u8],
    expected_len: u64,
) -> Result<(), ZipError> {
    let mut file = File::open(path)?;
    let mut remaining = expected_len;
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            return Err(ZipError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "file shrank while archiving",
            )));
        }
        out.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

/// Computes IEEE 802.3 CRC-32 for `bytes`.
#[must_use]
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    !update_crc32(!0_u32, bytes)
}

fn update_crc32(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn unique_zip_root_name(base: &str, used: &mut Vec<String>) -> String {
    let clean = base.replace(['/', '\\'], "_");
    if !used.iter().any(|u| u.eq_ignore_ascii_case(&clean)) {
        used.push(clean.clone());
        return clean;
    }
    let (stem, ext) = split_stem_ext(&clean);
    for n in 2_usize..=10_000 {
        let candidate = if ext.is_empty() {
            format!("{stem}_{n}")
        } else {
            format!("{stem}_{n}.{ext}")
        };
        if !used.iter().any(|u| u.eq_ignore_ascii_case(&candidate)) {
            used.push(candidate.clone());
            return candidate;
        }
    }
    clean
}

fn split_stem_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

fn unique_archive_path(dir: &Path) -> PathBuf {
    let base = dir.join("Archive.zip");
    if fs::symlink_metadata(&base).is_err() {
        return base;
    }
    for n in 2_usize..=10_000 {
        let candidate = dir.join(format!("Archive {n}.zip"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    dir.join(format!(
        "Archive-{}.zip",
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

fn allocate_temp_zip_path(dir: &Path) -> PathBuf {
    let pid = std::process::id();
    loop {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!(".flash-archive-{pid}-{seq}.zip.tmp"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
}
