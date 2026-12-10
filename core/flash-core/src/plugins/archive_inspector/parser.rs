//! Pure-Rust ZIP Central Directory and POSIX ustar TAR parser with ZIP-slip & ZIP-bomb guards.

use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use crate::error::Error;

/// Maximum entries permitted in an archive during inspection/extraction.
pub const MAX_ARCHIVE_ENTRIES: usize = 2_000;

/// Maximum total uncompressed bytes permitted during extraction (256 MiB).
pub const MAX_TOTAL_EXTRACTED_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum uncompressed bytes permitted for any single entry (128 MiB).
pub const MAX_SINGLE_ENTRY_BYTES: u64 = 128 * 1024 * 1024;

/// Maximum raw archive size read into memory for inspection (256 MiB).
const MAX_ARCHIVE_FILE_BYTES: u64 = 256 * 1024 * 1024;

const ZIP_EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const ZIP_CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const ZIP_LFH_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

/// Detected archive container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// ZIP archive (Central Directory).
    Zip,
    /// POSIX ustar / classic 512-byte TAR archive.
    Tar,
}

impl ArchiveFormat {
    /// Short display name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::Tar => "TAR",
        }
    }
}

/// Entry storage/compression method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryMethod {
    /// Uncompressed ZIP Stored (method 0).
    Stored,
    /// ZIP Deflate (method 8).
    Deflate,
    /// TAR regular file or directory.
    Tar,
    /// Other ZIP compression method ID.
    Other(u16),
}

impl EntryMethod {
    /// Concise display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stored => "Stored",
            Self::Deflate => "Deflate",
            Self::Tar => "Tar",
            Self::Other(_) => "Compressed",
        }
    }
}

/// One inspected archive entry (zero bytes extracted during inspection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    /// Raw entry name stored in the archive.
    pub name: String,
    /// Uncompressed byte length.
    pub uncompressed_size: u64,
    /// Compressed byte length (equals `uncompressed_size` for TAR / Stored).
    pub compressed_size: u64,
    /// Compression/storage method.
    pub method: EntryMethod,
    /// True when the entry represents a directory.
    pub is_dir: bool,
    /// Security violation message if the entry fails ZIP-slip, symlink, or size checks.
    pub security_warning: Option<String>,
    /// Offset of ZIP local file header or TAR payload inside the archive bytes.
    pub data_offset: u64,
}

/// Complete inspection summary for one archive file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSummary {
    /// Backing archive path.
    pub path: PathBuf,
    /// Detected format.
    pub format: ArchiveFormat,
    /// Inspected entries.
    pub entries: Vec<ArchiveEntry>,
    /// Sum of uncompressed entry sizes.
    pub total_uncompressed: u64,
    /// Sum of compressed entry sizes.
    pub total_compressed: u64,
    /// Archive-level security warnings (e.g. entry cap or total size cap exceeded).
    pub warnings: Vec<String>,
}

impl ArchiveSummary {
    /// True when any entry or archive-level security check failed.
    #[must_use]
    pub fn has_security_issues(&self) -> bool {
        !self.warnings.is_empty() || self.entries.iter().any(|e| e.security_warning.is_some())
    }

    /// Count of unsafe entries.
    #[must_use]
    pub fn unsafe_entry_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.security_warning.is_some())
            .count()
    }
}

/// Result of a safe sibling folder extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractionResult {
    /// Newly created sibling output directory.
    pub output_dir: PathBuf,
    /// Number of files written.
    pub files_extracted: usize,
    /// Total bytes written.
    pub bytes_extracted: u64,
}

/// Validates an archive member path against ZIP-slip, absolute paths, drive prefixes, and NUL bytes.
///
/// Returns `Ok(normalized_relative_path)` when safe, or `Err(reason)` when unsafe.
pub fn validate_entry_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() {
        return Err("empty entry path".to_owned());
    }
    if raw.contains('\0') {
        return Err("NUL byte in entry path".to_owned());
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err("absolute path is forbidden".to_owned());
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("drive letter prefix is forbidden".to_owned());
    }
    if raw.contains(':') {
        return Err("colon/stream prefix is forbidden".to_owned());
    }

    let mut clean = PathBuf::new();
    for segment in raw.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err("path traversal ('..') is forbidden".to_owned());
        }
        clean.push(segment);
    }

    if clean.as_os_str().is_empty() {
        return Err("entry path resolves to empty".to_owned());
    }
    for comp in clean.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err("non-normal path component is forbidden".to_owned());
        }
    }
    Ok(clean)
}

/// Bytes read per step while loading an archive (1 MiB), so a stop request is seen within one
/// step even for an archive near the inspection cap.
const READ_CHUNK_BYTES: usize = 1024 * 1024;

/// Inspects a ZIP or TAR file on disk without extracting a single byte. The file is read in
/// [`READ_CHUNK_BYTES`] steps, asking `is_cancelled` before each; `Ok(None)` means it stopped the
/// read.
pub fn inspect_archive_file(
    path: &Path,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Option<ArchiveSummary>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("cannot read archive metadata: {e}"))?;
    if !meta.is_file() {
        return Err("path is not a regular file".to_owned());
    }
    let too_large = || {
        format!(
            "archive exceeds {} inspection cap",
            format_bytes(MAX_ARCHIVE_FILE_BYTES)
        )
    };
    if meta.len() > MAX_ARCHIVE_FILE_BYTES {
        return Err(too_large());
    }
    let file = fs::File::open(path).map_err(|e| format!("cannot read archive: {e}"))?;
    // One byte past the cap is enough to see that the file grew beyond it.
    let mut reader = file.take(MAX_ARCHIVE_FILE_BYTES + 1);
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    let mut chunk = vec![0u8; READ_CHUNK_BYTES];
    loop {
        if is_cancelled() {
            return Ok(None);
        }
        let n = reader
            .read(&mut chunk)
            .map_err(|e| format!("cannot read archive: {e}"))?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    if bytes.len() as u64 > MAX_ARCHIVE_FILE_BYTES {
        return Err(too_large());
    }
    inspect_archive_bytes(path, &bytes).map(Some)
}

/// Inspects raw archive bytes (auto-detecting ZIP vs TAR).
pub fn inspect_archive_bytes(path: &Path, bytes: &[u8]) -> Result<ArchiveSummary, String> {
    if bytes.len() >= 22 && find_zip_eocd(bytes).is_some() {
        inspect_zip(path, bytes)
    } else if bytes.len() >= 512 && looks_like_tar(bytes) {
        inspect_tar(path, bytes)
    } else {
        Err("unsupported archive format (expected .zip or .tar)".to_owned())
    }
}

/// Inspects a ZIP archive using its Central Directory without extracting any payload.
pub fn inspect_zip(path: &Path, bytes: &[u8]) -> Result<ArchiveSummary, String> {
    let eocd_pos =
        find_zip_eocd(bytes).ok_or_else(|| "missing ZIP End of Central Directory".to_owned())?;
    let total_entries = usize::from(read_u16_le(bytes, eocd_pos + 10)?);
    let cd_size = usize::try_from(read_u32_le(bytes, eocd_pos + 12)?).unwrap_or(usize::MAX);
    let cd_offset = usize::try_from(read_u32_le(bytes, eocd_pos + 16)?).unwrap_or(usize::MAX);

    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| "corrupt ZIP Central Directory bounds".to_owned())?;

    let mut warnings = Vec::new();
    if total_entries > MAX_ARCHIVE_ENTRIES {
        warnings.push(format!(
            "entry count {total_entries} exceeds safe limit {MAX_ARCHIVE_ENTRIES}"
        ));
    }

    let mut entries = Vec::with_capacity(total_entries.min(MAX_ARCHIVE_ENTRIES));
    let mut total_uncompressed = 0u64;
    let mut total_compressed = 0u64;
    let mut pos = cd_offset;

    while pos < cd_end && entries.len() < MAX_ARCHIVE_ENTRIES {
        if pos + 46 > cd_end || bytes[pos..pos + 4] != ZIP_CD_SIG {
            return Err("corrupt ZIP Central Directory entry signature".to_owned());
        }
        let method_id = read_u16_le(bytes, pos + 10)?;
        let compressed = u64::from(read_u32_le(bytes, pos + 20)?);
        let uncompressed = u64::from(read_u32_le(bytes, pos + 24)?);
        let name_len = usize::from(read_u16_le(bytes, pos + 28)?);
        let extra_len = usize::from(read_u16_le(bytes, pos + 30)?);
        let comment_len = usize::from(read_u16_le(bytes, pos + 32)?);
        let ext_attr = read_u32_le(bytes, pos + 38)?;
        let local_header_offset = u64::from(read_u32_le(bytes, pos + 42)?);

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let next_pos = name_end + extra_len + comment_len;
        if next_pos > cd_end {
            return Err("truncated ZIP Central Directory entry".to_owned());
        }

        let name = String::from_utf8_lossy(&bytes[name_start..name_end]).into_owned();
        let unix_mode = (ext_attr >> 16) & 0xF000;
        let is_symlink = unix_mode == 0xA000;
        let is_dir = name.ends_with('/') || name.ends_with('\\') || ((ext_attr & 0x10) != 0);

        let mut security_warning = if is_symlink {
            Some("symlink entry is forbidden".to_owned())
        } else {
            validate_entry_path(&name).err()
        };
        if security_warning.is_none() && uncompressed > MAX_SINGLE_ENTRY_BYTES {
            security_warning = Some(format!(
                "entry size {} exceeds per-file cap {}",
                format_bytes(uncompressed),
                format_bytes(MAX_SINGLE_ENTRY_BYTES)
            ));
        }

        let method = match method_id {
            0 => EntryMethod::Stored,
            8 => EntryMethod::Deflate,
            other => EntryMethod::Other(other),
        };

        total_uncompressed = total_uncompressed.saturating_add(uncompressed);
        total_compressed = total_compressed.saturating_add(compressed);

        entries.push(ArchiveEntry {
            name,
            uncompressed_size: uncompressed,
            compressed_size: compressed,
            method,
            is_dir,
            security_warning,
            data_offset: local_header_offset,
        });
        pos = next_pos;
    }

    if total_uncompressed > MAX_TOTAL_EXTRACTED_BYTES {
        warnings.push(format!(
            "total extracted size {} exceeds safe limit {}",
            format_bytes(total_uncompressed),
            format_bytes(MAX_TOTAL_EXTRACTED_BYTES)
        ));
    }

    Ok(ArchiveSummary {
        path: path.to_path_buf(),
        format: ArchiveFormat::Zip,
        entries,
        total_uncompressed,
        total_compressed,
        warnings,
    })
}

/// Inspects a POSIX ustar TAR archive without extracting any payload.
pub fn inspect_tar(path: &Path, bytes: &[u8]) -> Result<ArchiveSummary, String> {
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut total_uncompressed = 0u64;
    let mut offset = 0usize;

    while offset + 512 <= bytes.len() {
        let header = &bytes[offset..offset + 512];
        if header.iter().all(|&b| b == 0) {
            break;
        }
        if entries.len() >= MAX_ARCHIVE_ENTRIES {
            warnings.push(format!(
                "archive exceeds safe limit of {MAX_ARCHIVE_ENTRIES} entries"
            ));
            break;
        }

        let name_part = read_tar_str(&header[0..100]);
        let prefix_part = read_tar_str(&header[345..500]);
        let name = if prefix_part.is_empty() {
            name_part
        } else {
            format!("{prefix_part}/{name_part}")
        };
        let size = parse_tar_octal(&header[124..136])
            .ok_or_else(|| "corrupt TAR entry size field".to_owned())?;
        let typeflag = header[156];
        let is_dir = typeflag == b'5' || name.ends_with('/');

        let mut security_warning = match typeflag {
            b'1' => Some("hardlink TAR entry is forbidden".to_owned()),
            b'2' => Some("symlink TAR entry is forbidden".to_owned()),
            b'3' | b'4' | b'6' => Some("device/FIFO TAR entry is forbidden".to_owned()),
            _ => validate_entry_path(&name).err(),
        };
        if security_warning.is_none() && size > MAX_SINGLE_ENTRY_BYTES {
            security_warning = Some(format!(
                "entry size {} exceeds per-file cap {}",
                format_bytes(size),
                format_bytes(MAX_SINGLE_ENTRY_BYTES)
            ));
        }

        let data_offset = offset + 512;
        let padded = usize::try_from(size)
            .ok()
            .and_then(|s| s.checked_add(511))
            .map(|s| (s / 512) * 512)
            .ok_or_else(|| "TAR entry size overflow".to_owned())?;
        let next_offset = data_offset
            .checked_add(padded)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| "truncated TAR archive payload".to_owned())?;

        total_uncompressed = total_uncompressed.saturating_add(size);
        entries.push(ArchiveEntry {
            name,
            uncompressed_size: size,
            compressed_size: size,
            method: EntryMethod::Tar,
            is_dir,
            security_warning,
            data_offset: u64::try_from(data_offset).unwrap_or(u64::MAX),
        });
        offset = next_offset;
    }

    if total_uncompressed > MAX_TOTAL_EXTRACTED_BYTES {
        warnings.push(format!(
            "total extracted size {} exceeds safe limit {}",
            format_bytes(total_uncompressed),
            format_bytes(MAX_TOTAL_EXTRACTED_BYTES)
        ));
    }

    Ok(ArchiveSummary {
        path: path.to_path_buf(),
        format: ArchiveFormat::Tar,
        entries,
        total_uncompressed,
        total_compressed: total_uncompressed,
        warnings,
    })
}

/// Safely extracts a validated TAR or Stored ZIP archive into a brand-new sibling directory.
pub fn extract_to_sibling(archive_path: &Path) -> Result<ExtractionResult, Error> {
    let bytes = fs::read(archive_path).map_err(|_| Error::NotFound {
        what: "archive_file",
    })?;
    let summary =
        inspect_archive_bytes(archive_path, &bytes).map_err(|_| Error::InvalidArgument {
            what: "archive_format",
        })?;

    if summary.has_security_issues() {
        return Err(Error::InvalidArgument {
            what: "unsafe_archive",
        });
    }

    // Verify all ZIP entries are Stored (method 0) before creating any output folder.
    if summary.format == ArchiveFormat::Zip
        && summary
            .entries
            .iter()
            .any(|e| !e.is_dir && e.method != EntryMethod::Stored)
    {
        return Err(Error::InvalidArgument {
            what: "compressed_zip_method",
        });
    }

    let output_dir = allocate_sibling_dir(archive_path)?;
    fs::create_dir_all(&output_dir).map_err(|_| Error::InvalidArgument { what: "output_dir" })?;

    let mut files_extracted = 0usize;
    let mut bytes_extracted = 0u64;

    for entry in &summary.entries {
        let rel = validate_entry_path(&entry.name).map_err(|_| Error::InvalidArgument {
            what: "unsafe_archive",
        })?;
        let dest = output_dir.join(&rel);
        if entry.is_dir {
            fs::create_dir_all(&dest).map_err(|_| Error::InvalidArgument { what: "output_dir" })?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| Error::InvalidArgument { what: "output_dir" })?;
        }
        let payload = match summary.format {
            ArchiveFormat::Tar => slice_tar_payload(&bytes, entry)?,
            ArchiveFormat::Zip => slice_zip_stored_payload(&bytes, entry)?,
        };
        bytes_extracted = bytes_extracted.saturating_add(u64::try_from(payload.len()).unwrap_or(0));
        if bytes_extracted > MAX_TOTAL_EXTRACTED_BYTES {
            return Err(Error::InvalidArgument {
                what: "archive_size_cap",
            });
        }
        fs::write(&dest, payload).map_err(|_| Error::InvalidArgument {
            what: "extract_write",
        })?;
        files_extracted += 1;
    }

    Ok(ExtractionResult {
        output_dir,
        files_extracted,
        bytes_extracted,
    })
}

/// Formats a plain-text contents manifest for `Copy Contents Manifest`.
#[must_use]
pub fn format_contents_manifest(summary: &ArchiveSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Flash Archive Manifest: {} ({}, {} entries, {} uncompressed)",
        summary.path.display(),
        summary.format.label(),
        summary.entries.len(),
        format_bytes(summary.total_uncompressed),
    );
    for w in &summary.warnings {
        let _ = writeln!(out, "WARNING: {w}");
    }
    for entry in &summary.entries {
        let kind = if entry.is_dir {
            "DIR"
        } else {
            entry.method.label()
        };
        if let Some(warn) = &entry.security_warning {
            let _ = writeln!(out, "- [UNSAFE: {warn}] {} ({kind})", entry.name);
        } else {
            let _ = writeln!(
                out,
                "- {} ({kind}, {} -> {})",
                entry.name,
                format_bytes(entry.compressed_size),
                format_bytes(entry.uncompressed_size),
            );
        }
    }
    out
}

/// Formats a byte count cleanly (`B`, `KB`, `MB`, `GB`).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "human-readable file size display"
)]
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

fn allocate_sibling_dir(archive_path: &Path) -> Result<PathBuf, Error> {
    let parent = archive_path.parent().ok_or(Error::InvalidArgument {
        what: "archive_parent",
    })?;
    let stem = archive_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("extracted");
    let first = parent.join(stem);
    if !first.exists() {
        return Ok(first);
    }
    for idx in 2u32..=10_000 {
        let candidate = parent.join(format!("{stem} ({idx})"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(Error::InvalidArgument {
        what: "sibling_dir_exhausted",
    })
}

fn slice_tar_payload<'a>(bytes: &'a [u8], entry: &ArchiveEntry) -> Result<&'a [u8], Error> {
    let start = usize::try_from(entry.data_offset)
        .map_err(|_| Error::InvalidArgument { what: "tar_offset" })?;
    let len = usize::try_from(entry.uncompressed_size)
        .map_err(|_| Error::InvalidArgument { what: "tar_size" })?;
    let end = start
        .checked_add(len)
        .ok_or(Error::InvalidArgument { what: "tar_bounds" })?;
    bytes.get(start..end).ok_or(Error::InvalidArgument {
        what: "tar_truncated",
    })
}

fn slice_zip_stored_payload<'a>(bytes: &'a [u8], entry: &ArchiveEntry) -> Result<&'a [u8], Error> {
    let lfh = usize::try_from(entry.data_offset)
        .map_err(|_| Error::InvalidArgument { what: "zip_offset" })?;
    if lfh + 30 > bytes.len() || bytes[lfh..lfh + 4] != ZIP_LFH_SIG {
        return Err(Error::InvalidArgument {
            what: "zip_local_header",
        });
    }
    let name_len =
        usize::from(
            read_u16_le(bytes, lfh + 26).map_err(|_| Error::InvalidArgument {
                what: "zip_local_header",
            })?,
        );
    let extra_len =
        usize::from(
            read_u16_le(bytes, lfh + 28).map_err(|_| Error::InvalidArgument {
                what: "zip_local_header",
            })?,
        );
    let start = lfh + 30 + name_len + extra_len;
    let len = usize::try_from(entry.uncompressed_size)
        .map_err(|_| Error::InvalidArgument { what: "zip_size" })?;
    let end = start
        .checked_add(len)
        .ok_or(Error::InvalidArgument { what: "zip_bounds" })?;
    bytes.get(start..end).ok_or(Error::InvalidArgument {
        what: "zip_truncated",
    })
}

fn find_zip_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min_start = bytes.len().saturating_sub(65_557);
    let mut pos = bytes.len() - 22;
    loop {
        if bytes[pos..pos + 4] == ZIP_EOCD_SIG {
            return Some(pos);
        }
        if pos == min_start {
            return None;
        }
        pos -= 1;
    }
}

fn looks_like_tar(bytes: &[u8]) -> bool {
    if bytes.len() < 512 {
        return false;
    }
    if &bytes[257..262] == b"ustar" {
        return true;
    }
    // Fallback: verify classic TAR header checksum.
    let Some(expected) = parse_tar_octal(&bytes[148..156]) else {
        return false;
    };
    let sum: u64 = bytes[..512]
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32u64
            } else {
                u64::from(b)
            }
        })
        .sum();
    sum == expected && sum > 0
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| "unexpected EOF reading u16".to_owned())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "unexpected EOF reading u32".to_owned())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_tar_str(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_owned()
}

fn parse_tar_octal(slice: &[u8]) -> Option<u64> {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let text = std::str::from_utf8(&slice[..end]).ok()?.trim();
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}
