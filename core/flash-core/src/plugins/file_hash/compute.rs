//! Streaming SHA-256 + BLAKE3 file hashing and constant-time digest verification.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ring::digest::{Context, SHA256};

use crate::error::Error;
use crate::search::Shared;
use crate::sync::lock;

const STREAM_BUF_BYTES: usize = 64 * 1024;

/// Computed SHA-256 and BLAKE3 digests for one regular file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDigests {
    /// Path of the hashed file.
    pub path: PathBuf,
    /// File length in bytes.
    pub bytes: u64,
    /// Lowercase 64-character hexadecimal SHA-256 digest.
    pub sha256_hex: String,
    /// Lowercase 64-character hexadecimal BLAKE3 digest.
    pub blake3_hex: String,
}

/// Outcome of comparing a user-supplied expected hash against a file's computed digests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyStatus {
    /// Expected digest matches the file's SHA-256 digest.
    MatchSha256,
    /// Expected digest matches the file's BLAKE3 digest.
    MatchBlake3,
    /// Expected digest matches neither SHA-256 nor BLAKE3.
    Mismatch,
}

/// Largest file hashed (16 GiB): big enough for disk images, small enough that a typed path to a
/// huge file cannot keep the search thread reading for minutes.
pub const MAX_HASH_FILE_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// What [`hash_file`] reports for a file past its byte cap.
pub const HASH_TOO_LARGE: &str = "hash_too_large";

/// Streams `path` in 64 KiB chunks and computes both SHA-256 and BLAKE3 in a single pass.
/// `is_cancelled` is asked before every chunk and `Ok(None)` means it stopped the hash; a file
/// over `max_bytes` (checked before and while reading) fails with [`HASH_TOO_LARGE`], since a
/// digest of part of a file is no digest of the file.
pub fn hash_file(
    path: &Path,
    max_bytes: u64,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Option<FileDigests>, Error> {
    let meta = fs::metadata(path).map_err(|source| Error::Io {
        context: "reading file metadata for hash",
        source,
    })?;
    if !meta.is_file() {
        return Err(Error::InvalidArgument {
            what: "hash_target",
        });
    }
    if meta.len() > max_bytes {
        return Err(Error::InvalidArgument {
            what: HASH_TOO_LARGE,
        });
    }
    let file = File::open(path).map_err(|source| Error::Io {
        context: "opening file for hash",
        source,
    })?;
    // One byte past the cap is enough to see that a file grew beyond it while being read.
    let mut reader =
        BufReader::with_capacity(STREAM_BUF_BYTES, file).take(max_bytes.saturating_add(1));
    let mut sha = Context::new(&SHA256);
    let mut b3 = blake3::Hasher::new();
    let mut buf = vec![0u8; STREAM_BUF_BYTES];
    let mut total_bytes = 0u64;

    loop {
        if is_cancelled() {
            return Ok(None);
        }
        let n = reader.read(&mut buf).map_err(|source| Error::Io {
            context: "reading file for hash",
            source,
        })?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        sha.update(chunk);
        b3.update(chunk);
        total_bytes = total_bytes.saturating_add(n as u64);
    }
    if total_bytes > max_bytes {
        return Err(Error::InvalidArgument {
            what: HASH_TOO_LARGE,
        });
    }

    let sha_digest = sha.finish();
    let b3_digest = b3.finalize();
    Ok(Some(FileDigests {
        path: path.to_path_buf(),
        bytes: total_bytes,
        sha256_hex: to_lower_hex(sha_digest.as_ref()),
        blake3_hex: b3_digest.to_hex().to_string(),
    }))
}

fn to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn normalize_expected_hex(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .or_else(|| trimmed.strip_prefix("blake3:"))
        .or_else(|| trimmed.strip_prefix("BLAKE3:"))
        .unwrap_or(trimmed);
    stripped.trim().to_ascii_lowercase()
}

/// Compares `expected` and `actual` hexadecimal digests in constant time after normalizing
/// whitespace, case, and optional `sha256:` / `blake3:` prefix.
#[must_use]
pub fn constant_time_hex_eq(expected: &str, actual: &str) -> bool {
    let norm_expected = normalize_expected_hex(expected);
    let norm_actual = normalize_expected_hex(actual);
    if norm_expected.len() != 64
        || norm_actual.len() != 64
        || !norm_expected.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return false;
    }
    let mut diff = 0u8;
    for (&a, &b) in norm_expected.as_bytes().iter().zip(norm_actual.as_bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Checks `expected` against both SHA-256 and BLAKE3 digests of `digests` in constant time.
#[must_use]
pub fn verify_against(digests: &FileDigests, expected: &str) -> VerifyStatus {
    if constant_time_hex_eq(expected, &digests.sha256_hex) {
        VerifyStatus::MatchSha256
    } else if constant_time_hex_eq(expected, &digests.blake3_hex) {
        VerifyStatus::MatchBlake3
    } else {
        VerifyStatus::Mismatch
    }
}

#[derive(Debug, Clone)]
struct CachedHash {
    path: PathBuf,
    len: u64,
    mtime: Option<SystemTime>,
    digests: FileDigests,
}

#[derive(Debug, Default)]
struct FileHashInner {
    active_path: Option<PathBuf>,
    cached: Option<CachedHash>,
}

/// Shared state caching the active file and most recent streaming digest calculation.
pub struct FileHashState {
    home_dir: Option<PathBuf>,
    search: Arc<Shared>,
    inner: Mutex<FileHashInner>,
}

impl std::fmt::Debug for FileHashState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = lock(&self.inner);
        f.debug_struct("FileHashState")
            .field("active_path", &inner.active_path)
            .finish_non_exhaustive()
    }
}

impl FileHashState {
    /// Creates an empty hash verifier state.
    #[must_use]
    pub(crate) fn new(home_dir: Option<PathBuf>, search: Arc<Shared>) -> Self {
        Self {
            home_dir,
            search,
            inner: Mutex::new(FileHashInner::default()),
        }
    }

    /// Sets the active file path to verify (e.g. from selection or tests).
    pub fn set_active_path(&self, path: Option<PathBuf>) {
        let mut inner = lock(&self.inner);
        inner.active_path = path;
        drop(inner);
        self.search.mark_stale();
    }

    /// Returns the currently selected active file path, if any.
    #[must_use]
    pub fn active_path(&self) -> Option<PathBuf> {
        lock(&self.inner).active_path.clone()
    }

    /// Expands a leading `~/` against `home_dir` if configured.
    #[must_use]
    pub(crate) fn expand_path(&self, raw: &str) -> PathBuf {
        let trimmed = raw.trim().trim_matches('"');
        if let Some(rest) = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
            && let Some(home) = &self.home_dir
        {
            return home.join(rest);
        }
        PathBuf::from(trimmed)
    }

    /// Returns cached digests for `path` if its size and mtime still match, otherwise streams
    /// and caches fresh digests within [`MAX_HASH_FILE_BYTES`]. `Ok(None)` when `is_cancelled`
    /// stopped the hash; nothing is cached then.
    pub fn digests_for(
        &self,
        path: &Path,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<FileDigests>, Error> {
        let meta = fs::metadata(path).map_err(|source| Error::Io {
            context: "reading file metadata for hash",
            source,
        })?;
        if !meta.is_file() {
            return Err(Error::InvalidArgument {
                what: "hash_target",
            });
        }
        let len = meta.len();
        let mtime = meta.modified().ok();
        {
            let inner = lock(&self.inner);
            if let Some(cached) = &inner.cached
                && cached.path == path
                && cached.len == len
                && cached.mtime == mtime
            {
                return Ok(Some(cached.digests.clone()));
            }
        }
        let Some(digests) = hash_file(path, MAX_HASH_FILE_BYTES, is_cancelled)? else {
            return Ok(None);
        };
        let mut inner = lock(&self.inner);
        inner.cached = Some(CachedHash {
            path: path.to_path_buf(),
            len,
            mtime,
            digests: digests.clone(),
        });
        Ok(Some(digests))
    }
}
