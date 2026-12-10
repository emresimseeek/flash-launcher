//! Strict relative path validation and symlink/junction checks for plugin files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::CapError;

const MAX_PATH_BYTES: usize = 255;
const MAX_COMPONENTS: usize = 8;
const MAX_COMPONENT_BYTES: usize = 64;

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validates a relative plugin file path (1..=8 components, ASCII `[A-Za-z0-9._-]`, no leading
/// dot, no Windows reserved names, no `\`, no `:`, at most 255 bytes).
pub fn validate_rel_path(path: &str) -> Result<Vec<&str>, CapError> {
    if path.is_empty()
        || path.len() > MAX_PATH_BYTES
        || !path.is_ascii()
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path.contains('\0')
    {
        return Err(CapError::denied("invalid file path"));
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_COMPONENTS {
        return Err(CapError::denied("path depth exceeds limit"));
    }
    for part in &parts {
        validate_component(part)?;
    }
    Ok(parts)
}

/// Validates an optional directory path for `files.list` (empty or `None` means the root).
pub fn validate_dir_path(dir: Option<&str>) -> Result<Vec<&str>, CapError> {
    match dir {
        None | Some("") => Ok(Vec::new()),
        Some(path) => validate_rel_path(path),
    }
}

fn validate_component(part: &str) -> Result<(), CapError> {
    if part.is_empty() || part.len() > MAX_COMPONENT_BYTES {
        return Err(CapError::denied("invalid path component length"));
    }
    if part == "." || part == ".." || part.starts_with('.') {
        return Err(CapError::denied("hidden or dot path component not allowed"));
    }
    if !part
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(CapError::denied("invalid character in path component"));
    }
    let stem = part.split('.').next().unwrap_or(part);
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return Err(CapError::denied("reserved file name not allowed"));
    }
    Ok(())
}

/// Resolves `components` under `root`, checking `symlink_metadata` at every existing prefix and
/// refusing any symlink or Windows reparse point (junction).
pub fn resolve_no_links(root: &Path, components: &[&str]) -> Result<PathBuf, CapError> {
    if let Ok(meta) = fs::symlink_metadata(root)
        && is_link_or_reparse(&meta)
    {
        return Err(CapError::denied("symlink or junction not allowed"));
    }
    let mut current = root.to_path_buf();
    for part in components {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if is_link_or_reparse(&meta) {
                    return Err(CapError::denied("symlink or junction not allowed"));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(CapError::denied("path cannot be inspected")),
        }
    }
    Ok(current)
}

#[must_use]
pub fn is_link_or_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
