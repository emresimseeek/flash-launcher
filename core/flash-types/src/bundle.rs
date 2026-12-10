//! Deterministic source and package bundle codec.
//!
//! Turning a plugin folder into one canonical byte stream ensures the digest an author sees
//! locally is identical to the digest the store pipeline judges, without links, file modes,
//! owners, timestamps or compression ever entering the format.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The bundle header version line (`flash-bundle 1`).
pub const BUNDLE_FORMAT_VERSION: u32 = 1;
/// Maximum byte length of a single bundle entry path, matching common filesystem component limits.
pub const BUNDLE_PATH_BYTES: usize = 255;
/// Maximum number of files in a single bundle, bounding decode work and directory fan-out.
pub const BUNDLE_FILES: usize = 2_000;
/// Maximum combined content size of all files in a bundle (16 MiB).
pub const BUNDLE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum content size of a single file in a bundle (4 MiB).
pub const BUNDLE_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Media type for uploading a plugin source bundle.
pub const SOURCE_BUNDLE_CONTENT_TYPE: &str = "application/vnd.flash.source-bundle";
/// Media type for a built plugin package bundle.
pub const PACKAGE_BUNDLE_CONTENT_TYPE: &str = "application/vnd.flash.package-bundle";

/// Maximum decimal digits allowed in a bundle file count or entry byte length.
const MAX_LENGTH_DIGITS: usize = 9;
const HEADER_PREFIX: &[u8] = b"flash-bundle 1\n";
const KIND_PREFIX: &[u8] = b"kind ";
const FILES_PREFIX: &[u8] = b"files ";

/// Whether a bundle holds an author's plugin source or a built box package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BundleKind {
    Source,
    Package,
    /// A kind newer than this crate. Encoders never write it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl BundleKind {
    /// The wire name written in the bundle header.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Package => "package",
            Self::Unknown => "unknown",
        }
    }
}

/// Resource limits applied while decoding a bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleCaps {
    pub max_files: usize,
    pub max_total_bytes: usize,
    pub max_file_bytes: usize,
}

impl BundleCaps {
    /// The standard store limits for source and package bundles.
    pub const DEFAULT: Self = Self {
        max_files: BUNDLE_FILES,
        max_total_bytes: BUNDLE_BYTES,
        max_file_bytes: BUNDLE_FILE_BYTES,
    };
}

impl Default for BundleCaps {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One validated file inside a decoded bundle, borrowing directly from the input buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleEntry<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
}

/// A decoded and validated bundle whose entries borrow from the caller's byte slice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecodedBundle<'a> {
    pub kind: BundleKind,
    pub files: Vec<BundleEntry<'a>>,
}

/// Why a bundle was refused during encoding or decoding.
///
/// The error carries only the offending entry index (when applicable) and a fixed structural
/// reason, never a file path or file content, so callers can log it safely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BundleRejected {
    Malformed {
        entry: Option<usize>,
        reason: &'static str,
    },
}

impl BundleRejected {
    const fn header(reason: &'static str) -> Self {
        Self::Malformed {
            entry: None,
            reason,
        }
    }

    const fn at(entry: usize, reason: &'static str) -> Self {
        Self::Malformed {
            entry: Some(entry),
            reason,
        }
    }
}

impl fmt::Display for BundleRejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed {
                entry: Some(index),
                reason,
            } => write!(f, "malformed bundle at entry {index}: {reason}"),
            Self::Malformed {
                entry: None,
                reason,
            } => write!(f, "malformed bundle: {reason}"),
        }
    }
}

impl std::error::Error for BundleRejected {}

/// Encodes `files` into a deterministic bundle of `kind`, sorting paths by raw UTF-8 bytes.
pub fn encode(kind: BundleKind, files: &[(&str, &[u8])]) -> Result<Vec<u8>, BundleRejected> {
    if matches!(kind, BundleKind::Unknown) {
        return Err(BundleRejected::header("unsupported bundle kind"));
    }
    if files.len() > BUNDLE_FILES {
        return Err(BundleRejected::header("file count exceeds cap"));
    }

    let mut sorted: Vec<(&str, &[u8])> = files.to_vec();
    sorted.sort_unstable_by(|(a, _), (b, _)| a.as_bytes().cmp(b.as_bytes()));

    let total_content = validate_sorted_entries(&sorted)?;
    // Reserve header + per-entry metadata + file bytes so encoding allocates once.
    let estimated_headers = 48 + sorted.len().saturating_mul(32);
    let mut out = Vec::with_capacity(estimated_headers.saturating_add(total_content));
    out.extend_from_slice(HEADER_PREFIX);
    out.extend_from_slice(KIND_PREFIX);
    out.extend_from_slice(kind.as_str().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(FILES_PREFIX);
    push_decimal(&mut out, sorted.len());
    out.push(b'\n');

    for (path, bytes) in sorted {
        push_decimal(&mut out, bytes.len());
        out.push(b' ');
        out.extend_from_slice(path.as_bytes());
        out.push(b'\n');
        out.extend_from_slice(bytes);
    }

    Ok(out)
}

/// Validates and decodes a bundle, returning slices borrowed from `bytes`.
pub fn decode(bytes: &[u8], caps: BundleCaps) -> Result<DecodedBundle<'_>, BundleRejected> {
    let mut rest = bytes
        .strip_prefix(HEADER_PREFIX)
        .ok_or_else(|| BundleRejected::header("missing or unsupported header"))?;

    let (kind_line, after_kind) = take_line(rest, None)?;
    let kind = parse_kind_line(kind_line)?;
    rest = after_kind;

    let (files_line, after_files) = take_line(rest, None)?;
    let count_raw = files_line
        .strip_prefix(FILES_PREFIX)
        .ok_or_else(|| BundleRejected::header("missing files header"))?;
    let file_count = parse_canonical_decimal(count_raw, None)?;
    if file_count > caps.max_files {
        return Err(BundleRejected::header("file count exceeds cap"));
    }
    rest = after_files;

    let mut entries = Vec::with_capacity(file_count);
    let mut total_bytes: usize = 0;
    let mut prev_path: Option<&str> = None;

    for index in 0..file_count {
        let (entry, next_rest) = decode_entry(rest, index, caps, &mut total_bytes, prev_path)?;
        prev_path = Some(entry.path);
        entries.push(entry);
        rest = next_rest;
    }

    if !rest.is_empty() {
        return Err(BundleRejected::header("trailing bytes after last entry"));
    }

    Ok(DecodedBundle {
        kind,
        files: entries,
    })
}

fn validate_sorted_entries(sorted: &[(&str, &[u8])]) -> Result<usize, BundleRejected> {
    let mut total_bytes: usize = 0;
    let mut prev_path: Option<&str> = None;

    for (index, &(path, content)) in sorted.iter().enumerate() {
        validate_path(path, index)?;
        if let Some(prev) = prev_path
            && prev.as_bytes() >= path.as_bytes()
        {
            return Err(BundleRejected::at(index, "duplicate or unsorted path"));
        }
        if content.len() > BUNDLE_FILE_BYTES {
            return Err(BundleRejected::at(index, "file size exceeds cap"));
        }
        total_bytes = total_bytes
            .checked_add(content.len())
            .filter(|&sum| sum <= BUNDLE_BYTES)
            .ok_or_else(|| BundleRejected::at(index, "total bundle size exceeds cap"))?;
        prev_path = Some(path);
    }

    Ok(total_bytes)
}

fn decode_entry<'a>(
    rest: &'a [u8],
    index: usize,
    caps: BundleCaps,
    total_bytes: &mut usize,
    prev_path: Option<&str>,
) -> Result<(BundleEntry<'a>, &'a [u8]), BundleRejected> {
    let (line, after_line) = take_line(rest, Some(index))?;
    let space_pos = line
        .iter()
        .position(|&b| b == b' ')
        .ok_or_else(|| BundleRejected::at(index, "missing space between length and path"))?;
    let len = parse_canonical_decimal(&line[..space_pos], Some(index))?;
    if len > caps.max_file_bytes {
        return Err(BundleRejected::at(index, "file size exceeds cap"));
    }
    *total_bytes = total_bytes
        .checked_add(len)
        .filter(|&sum| sum <= caps.max_total_bytes)
        .ok_or_else(|| BundleRejected::at(index, "total bundle size exceeds cap"))?;

    let path = std::str::from_utf8(&line[space_pos + 1..])
        .map_err(|_| BundleRejected::at(index, "path is not valid UTF-8"))?;
    validate_path(path, index)?;
    if let Some(prev) = prev_path
        && prev.as_bytes() >= path.as_bytes()
    {
        return Err(BundleRejected::at(
            index,
            "paths are not strictly ascending",
        ));
    }

    if after_line.len() < len {
        return Err(BundleRejected::at(index, "truncated file content"));
    }
    let (content, next_rest) = after_line.split_at(len);
    Ok((
        BundleEntry {
            path,
            bytes: content,
        },
        next_rest,
    ))
}

fn parse_kind_line(line: &[u8]) -> Result<BundleKind, BundleRejected> {
    let kind_raw = line
        .strip_prefix(KIND_PREFIX)
        .ok_or_else(|| BundleRejected::header("missing kind header"))?;
    match kind_raw {
        b"source" => Ok(BundleKind::Source),
        b"package" => Ok(BundleKind::Package),
        _ => Err(BundleRejected::header("unknown bundle kind")),
    }
}

fn take_line(bytes: &[u8], entry: Option<usize>) -> Result<(&[u8], &[u8]), BundleRejected> {
    let lf = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or(BundleRejected::Malformed {
            entry,
            reason: "unterminated header line",
        })?;
    Ok((&bytes[..lf], &bytes[lf + 1..]))
}

/// Parses 1..=9 ASCII digits with no leading zero (except `"0"` itself).
fn parse_canonical_decimal(bytes: &[u8], entry: Option<usize>) -> Result<usize, BundleRejected> {
    let err = |reason: &'static str| BundleRejected::Malformed { entry, reason };
    if bytes.is_empty() || bytes.len() > MAX_LENGTH_DIGITS {
        return Err(err("invalid decimal length"));
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return Err(err("leading zero in decimal length"));
    }
    let mut value: usize = 0;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return Err(err("non-digit in decimal length"));
        }
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(usize::from(b - b'0')))
            .ok_or_else(|| err("decimal length overflow"))?;
    }
    Ok(value)
}

/// Characters Windows refuses in a file name. A bundle is written to disk on every OS, so a name
/// that only some systems accept (or read as a drive, a stream or a second separator) never enters.
const WINDOWS_FORBIDDEN_CHARS: [char; 8] = ['\\', ':', '<', '>', '"', '|', '?', '*'];

/// Device names Windows opens instead of a file in every folder, with or without an extension.
/// The superscript digits count as digits there, and the two console names open the console.
const WINDOWS_DEVICE_NAMES: [&str; 30] = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "COM\u{b9}",
    "COM\u{b2}",
    "COM\u{b3}",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "LPT\u{b9}",
    "LPT\u{b2}",
    "LPT\u{b3}",
    "CONIN$",
    "CONOUT$",
];

/// Checks the rules on the text itself rather than through `std::path`, because the cloud and
/// the browser build parse paths the Unix way and must refuse exactly what a Windows client would.
fn validate_path(path: &str, index: usize) -> Result<(), BundleRejected> {
    if path.is_empty() || path.len() > BUNDLE_PATH_BYTES {
        return Err(BundleRejected::at(index, "path length out of bounds"));
    }
    if path.chars().any(char::is_control) {
        return Err(BundleRejected::at(index, "control character in path"));
    }
    if path.contains(WINDOWS_FORBIDDEN_CHARS) {
        return Err(BundleRejected::at(index, "reserved character in path"));
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(BundleRejected::at(index, "invalid path segment"));
        }
        // Windows drops a trailing dot or space, so `a.` and `a` would name one file.
        if segment.ends_with(['.', ' ']) {
            return Err(BundleRejected::at(
                index,
                "path segment ends in a dot or space",
            ));
        }
        if is_windows_device_name(segment) {
            return Err(BundleRejected::at(index, "reserved device name in path"));
        }
    }
    let is_plain_relative = std::path::Path::new(path)
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    if !is_plain_relative {
        return Err(BundleRejected::at(index, "path is not plain relative"));
    }
    Ok(())
}

fn is_windows_device_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .trim_end_matches(' ');
    WINDOWS_DEVICE_NAMES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
}

fn push_decimal(out: &mut Vec<u8>, value: usize) {
    use std::io::Write;
    // Writing into a Vec<u8> is infallible.
    let _ = write!(out, "{value}");
}
