//! Bounded cover-art loader matching `MediaEnrichmentService.swift`:
//! only `file://` (local) or `https://` sources, capped size, timeout, and LRU cache.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;

/// `MediaEnrichmentService.maxArtworkCache` = 32.
const MAX_CACHE_ENTRIES: usize = 32;
/// `MediaEnrichmentService.requestTimeoutSeconds` = 6 s.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
/// Safety cap for cover art payload bytes (5 MiB).
pub const MAX_ARTWORK_BYTES: usize = 5 * 1024 * 1024;

#[derive(Default)]
struct ArtCache {
    order: Vec<String>,
    bytes: HashMap<String, Vec<u8>>,
}

fn cache() -> &'static Mutex<ArtCache> {
    static CACHE: OnceLock<Mutex<ArtCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ArtCache::default()))
}

/// Validates that `url` uses an allowed scheme (`file://` or `https://`).
pub fn is_allowed_artwork_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("file://") || trimmed.starts_with("https://")
}

/// Loads raw image bytes from `file://` or `https://` with size and timeout bounds.
pub fn fetch_artwork_bytes(url: &str) -> Option<Vec<u8>> {
    let trimmed = url.trim();
    if !is_allowed_artwork_url(trimmed) {
        return None;
    }
    if let Ok(c) = cache().lock()
        && let Some(hit) = c.bytes.get(trimmed)
    {
        return Some(hit.clone());
    }

    let data = if let Some(rest) = trimmed.strip_prefix("file://") {
        let path = decode_file_uri(rest)?;
        read_local_bounded(&path)?
    } else if trimmed.starts_with("https://") {
        fetch_https_bounded(trimmed)?
    } else {
        return None;
    };

    if let Ok(mut c) = cache().lock() {
        if !c.bytes.contains_key(trimmed) {
            c.order.push(trimmed.to_owned());
            if c.order.len() > MAX_CACHE_ENTRIES {
                let oldest = c.order.remove(0);
                c.bytes.remove(&oldest);
            }
        }
        c.bytes.insert(trimmed.to_owned(), data.clone());
    }
    Some(data)
}

/// Decodes raw image bytes into a `gdk::Texture` on the GTK thread.
pub fn texture_from_bytes(bytes: &[u8]) -> Option<gdk::Texture> {
    gdk::Texture::from_bytes(&glib::Bytes::from(bytes)).ok()
}

fn decode_file_uri(rest: &str) -> Option<PathBuf> {
    let path_part = if let Some(stripped) = rest.strip_prefix("localhost/") {
        format!("/{stripped}")
    } else if rest.starts_with('/') {
        rest.to_owned()
    } else {
        return None;
    };
    let mut bytes = Vec::with_capacity(path_part.len());
    let raw = path_part.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && let (Some(h), Some(l)) = (hex_val(raw[i + 1]), hex_val(raw[i + 2]))
        {
            bytes.push((h << 4) | l);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    Some(PathBuf::from(decoded))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn read_local_bounded(path: &std::path::Path) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() as usize > MAX_ARTWORK_BYTES {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(MAX_ARTWORK_BYTES));
    file.take((MAX_ARTWORK_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.is_empty() || buf.len() > MAX_ARTWORK_BYTES {
        return None;
    }
    Some(buf)
}

fn fetch_https_bounded(url: &str) -> Option<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .max_redirects(3)
        .build()
        .new_agent();
    let resp = agent
        .get(url)
        .header(
            "User-Agent",
            "FlashLauncher/1.0 (https://github.com/emresimseeek/flash-launcher)",
        )
        .call()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let mut reader = resp
        .into_body()
        .into_reader()
        .take((MAX_ARTWORK_BYTES + 1) as u64);
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).ok()?;
    if buf.is_empty() || buf.len() > MAX_ARTWORK_BYTES {
        return None;
    }
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_local_file_and_https_urls() {
        assert!(is_allowed_artwork_url("file:///tmp/cover.png"));
        assert!(is_allowed_artwork_url("https://example.com/cover.jpg"));
        assert!(!is_allowed_artwork_url("http://example.com/cover.jpg"));
        assert!(!is_allowed_artwork_url("data:image/png;base64,AAAA"));
        assert!(!is_allowed_artwork_url("/etc/passwd"));
    }

    #[test]
    fn rejects_oversized_local_artwork() {
        let path = std::env::temp_dir().join(format!("flash-art-big-{}.bin", std::process::id()));
        let big = File::create(&path).unwrap();
        big.set_len((MAX_ARTWORK_BYTES + 16) as u64).unwrap();
        assert!(read_local_bounded(&path).is_none());
        let _ = fs::remove_file(&path);
    }
}
