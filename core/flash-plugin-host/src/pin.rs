//! Canonical BLAKE3 folder pin shared by `flash-core` install/loader checks and `flash dev`.
//!
//! Uses `flash_plugin_check::walk` so every caller agrees on file order, symlink rejection, and
//! folder size caps.

use std::fs;
use std::io;
use std::path::Path;

use flash_plugin_check::{Listed, WalkError, walk};

/// Prefix of a pinned folder hash; followed by 64 lowercase hex digits.
pub const PIN_PREFIX: &str = "blake3:";

const FILE_ENTRY: u8 = 0x01;
const LINK_ENTRY: u8 = 0x02;

/// Hashes `listing` under `folder` into `blake3:<64 lowercase hex>`, calling `on_file_read` once
/// per regular file opened.
pub fn hash_listing_with(
    folder: &Path,
    listing: &[Listed],
    mut on_file_read: impl FnMut(),
) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    for entry in listing {
        hasher.update(&[if entry.is_link {
            LINK_ENTRY
        } else {
            FILE_ENTRY
        }]);
        hasher.update(entry.relative.as_bytes());
        hasher.update(&[0]);
        let path = folder.join(&entry.relative);
        if entry.is_link {
            let target = link_text(&path)?;
            hasher.update(
                &u64::try_from(target.len())
                    .unwrap_or(u64::MAX)
                    .to_le_bytes(),
            );
            hasher.update(target.as_bytes());
        } else {
            hasher.update(&entry.size.to_le_bytes());
            on_file_read();
            let file = fs::File::open(&path)?;
            hasher.update_reader(io::Read::take(file, entry.size))?;
        }
    }
    Ok(format!("{PIN_PREFIX}{}", hasher.finalize().to_hex()))
}

/// Hashes `listing` under `folder` into `blake3:<64 lowercase hex>`.
pub fn hash_listing(folder: &Path, listing: &[Listed]) -> io::Result<String> {
    hash_listing_with(folder, listing, || {})
}

/// Walks and hashes `folder` into `blake3:<64 lowercase hex>` using the production walk caps.
pub fn pin_folder(folder: &Path) -> Result<String, WalkError> {
    let listing = walk(folder)?;
    hash_listing(folder, &listing).map_err(|_| WalkError::Unreadable)
}

/// Link target as text, with `/` separators so both OSes hash it alike.
fn link_text(path: &Path) -> io::Result<String> {
    let target = fs::read_link(path)?.to_string_lossy().into_owned();
    Ok(if cfg!(windows) {
        target.replace('\\', "/")
    } else {
        target
    })
}
