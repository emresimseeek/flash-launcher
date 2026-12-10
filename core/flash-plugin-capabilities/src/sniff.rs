//! Image magic-byte sniffing shared by `copyImage`, box `copyFile`, and box `revealFile`.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use flash_plugin_protocol::limits::COPY_IMAGE_BYTES;

use crate::path::is_link_or_reparse;

/// Supported image formats for clipboard copy, box file reveal/copy, and screenshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// PNG (`\x89PNG\r\n\x1a\n`).
    Png,
    /// GIF (`GIF87a` or `GIF89a`).
    Gif,
    /// JPEG (`\xFF\xD8\xFF`).
    Jpeg,
    /// HEIC / HEIF (`ftyp` box with major brand `heic`, `heix`, `mif1`, or `msf1`).
    Heic,
    /// TIFF (`II*\0` or `MM\0*`).
    Tiff,
}

impl ImageKind {
    /// Wire tag placed before LF in `COPY_IMAGE` / `PASTE_IMAGE` bridge args.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ImageKind::Png => "png",
            ImageKind::Gif => "gif",
            ImageKind::Jpeg => "jpeg",
            ImageKind::Heic => "heic",
            ImageKind::Tiff => "tiff",
        }
    }
}

/// Allowed image formats accepted by [`sniff_image_bytes_in`] and [`check_image_file_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFormats(u8);

impl ImageFormats {
    /// PNG, GIF, and JPEG (plugin rows, up to `COPY_IMAGE_BYTES`).
    pub const WEB: Self = Self(1 | 2 | 4);
    /// PNG, GIF, JPEG, HEIC/HEIF, and TIFF (screenshot rows, up to 64 MiB).
    pub const ALL: Self = Self(1 | 2 | 4 | 8 | 16);

    /// True when `kind` is part of this set.
    #[must_use]
    pub const fn contains(self, kind: ImageKind) -> bool {
        let bit = match kind {
            ImageKind::Png => 1,
            ImageKind::Gif => 2,
            ImageKind::Jpeg => 4,
            ImageKind::Heic => 8,
            ImageKind::Tiff => 16,
        };
        self.0 & bit != 0
    }
}

/// Why an image file check failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageCheckError {
    /// The file does not exist.
    NotFound,
    /// Not a regular file, symlink/reparse point, over the size cap, bad signature, or
    /// mismatched extension.
    Invalid,
}

/// Sniffs an image format in `allowed` from leading bytes (up to 16 bytes).
#[must_use]
pub fn sniff_image_bytes_in(bytes: &[u8], allowed: ImageFormats) -> Option<ImageKind> {
    let kind = if bytes.len() >= 8 && bytes[..8] == *b"\x89PNG\r\n\x1a\n" {
        ImageKind::Png
    } else if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        ImageKind::Gif
    } else if bytes.len() >= 3 && bytes[..3] == [0xFF, 0xD8, 0xFF] {
        ImageKind::Jpeg
    } else if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(&bytes[8..12], b"heic" | b"heix" | b"mif1" | b"msf1")
    {
        ImageKind::Heic
    } else if bytes.len() >= 4 && (&bytes[..4] == b"II*\0" || &bytes[..4] == b"MM\0*") {
        ImageKind::Tiff
    } else {
        return None;
    };
    allowed.contains(kind).then_some(kind)
}

/// Sniffs PNG, GIF, or JPEG from a file's leading bytes (up to 16 bytes).
#[must_use]
pub fn sniff_image_bytes(bytes: &[u8]) -> Option<ImageKind> {
    sniff_image_bytes_in(bytes, ImageFormats::WEB)
}

/// Returns true when `path`'s extension matches `kind` (case-insensitive).
#[must_use]
pub fn extension_matches_image(path: &Path, kind: ImageKind) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    match kind {
        ImageKind::Png => ext.eq_ignore_ascii_case("png"),
        ImageKind::Gif => ext.eq_ignore_ascii_case("gif"),
        ImageKind::Jpeg => ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"),
        ImageKind::Heic => ext.eq_ignore_ascii_case("heic") || ext.eq_ignore_ascii_case("heif"),
        ImageKind::Tiff => ext.eq_ignore_ascii_case("tif") || ext.eq_ignore_ascii_case("tiff"),
    }
}

/// `SF_DATALESS` from `<sys/stat.h>`: file data lives in the cloud only; opening it triggers download.
#[cfg(target_os = "macos")]
const SF_DATALESS: u32 = 0x4000_0000;

fn is_dataless(meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        meta.st_flags() & SF_DATALESS != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = meta;
        false
    }
}

/// Verifies that `path` is an existing regular non-link file of at most `max_bytes` whose
/// leading bytes match a format in `allowed` (and optionally whose extension matches that kind).
pub fn check_image_file_with(
    path: &Path,
    allowed: ImageFormats,
    max_bytes: u64,
    require_matching_ext: bool,
) -> Result<ImageKind, ImageCheckError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ImageCheckError::NotFound);
        }
        Err(_) => return Err(ImageCheckError::Invalid),
    };
    if is_link_or_reparse(&meta)
        || !meta.is_file()
        || is_dataless(&meta)
        || meta.len() == 0
        || meta.len() > max_bytes
    {
        return Err(ImageCheckError::Invalid);
    }
    let mut file = File::open(path).map_err(|_| ImageCheckError::Invalid)?;
    let mut head = [0u8; 16];
    let n = file.read(&mut head).map_err(|_| ImageCheckError::Invalid)?;
    let kind = sniff_image_bytes_in(&head[..n], allowed).ok_or(ImageCheckError::Invalid)?;
    if require_matching_ext && !extension_matches_image(path, kind) {
        return Err(ImageCheckError::Invalid);
    }
    Ok(kind)
}

/// Verifies that `path` is an existing regular non-link file of at most `COPY_IMAGE_BYTES` whose
/// leading bytes match PNG, GIF, or JPEG (and optionally whose extension matches that same kind).
pub fn check_image_file(
    path: &Path,
    require_matching_ext: bool,
) -> Result<ImageKind, ImageCheckError> {
    check_image_file_with(
        path,
        ImageFormats::WEB,
        COPY_IMAGE_BYTES,
        require_matching_ext,
    )
}
