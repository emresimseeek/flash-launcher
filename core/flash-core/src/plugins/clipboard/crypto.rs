//! At-rest encryption for clipboard history rows and side files.
//!
//! Uses `ring::aead::CHACHA20_POLY1305` with a 256-bit data-encryption key (`"clipboard.dek.v1"`)
//! stored in the OS keychain via [`HostServices`]. Text columns carry the `"flash:enc:v1:"`
//! prefix followed by standard base64 of `nonce (12 B) || ciphertext || tag (16 B)`. Side files
//! (`images/*`, `rich/*`) carry the 8-byte header `b"FLSHENC1"` followed by `nonce || ct || tag`.
//!
//! Keychain calls always run off the caller's thread so UI, search, and keystroke threads never
//! touch the OS keychain directly. Nothing here logs clip text, secrets, or paths.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_plugin_protocol::base64::{decode as b64_decode, encode as b64_encode};
use flash_store::{CLIP_HEAD_CHARS, ClipPut, ClipRewrittenRow, ClipRow, ClipStoredRow};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

use super::ClipKind;
use super::files::{IMAGES_DIR, RICH_DIR, SideFile};
use crate::cloud::{HostServices, SecretReadResult};
use crate::error::Error;
use crate::writer_state::fold_title_and_body;

/// Legacy v1 prefix marking an encrypted UTF-8 clipboard column (empty AAD).
pub(crate) const TEXT_PREFIX: &str = "flash:enc:v1:";
/// Current v2 prefix marking an AAD-bound encrypted UTF-8 clipboard column (`hash:column`).
pub(crate) const TEXT_PREFIX_V2: &str = "flash:enc:v2:";
/// 8-byte magic header marking an encrypted clipboard side file on disk.
pub(crate) const FILE_MAGIC: &[u8; 8] = b"FLSHENC1";

/// Builds the authenticated associated data binding a clipboard ciphertext to its row and column.
fn column_aad(hash: &[u8; 32], column: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(hash.len() + 1 + column.len());
    aad.extend_from_slice(hash);
    aad.push(b':');
    aad.extend_from_slice(column.as_bytes());
    aad
}
/// Keychain key name under which the 32-byte clipboard DEK is stored.
pub(crate) const KEY_NAME: &str = "clipboard.dek.v1";

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// Symmetric AEAD cipher holding the clipboard data-encryption key in memory.
pub(crate) struct ClipCipher {
    key: LessSafeKey,
    rng: SystemRandom,
}

impl std::fmt::Debug for ClipCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClipCipher([redacted])")
    }
}

impl ClipCipher {
    /// Builds a cipher from a raw 32-byte key.
    pub(crate) fn from_key_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != KEY_LEN {
            return Err(crypto_err("invalid clipboard encryption key length"));
        }
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, bytes)
            .map_err(|_| crypto_err("could not initialize clipboard cipher"))?;
        Ok(Self {
            key: LessSafeKey::new(unbound),
            rng: SystemRandom::new(),
        })
    }

    /// Reads an existing clipboard DEK from `host` off the calling thread, if present.
    pub(crate) fn load_existing(host: &Arc<dyn HostServices>) -> Result<Option<Self>, Error> {
        let host = Arc::clone(host);
        let result = run_off_thread(move || host.secret_read(KEY_NAME))?;
        match result {
            SecretReadResult::Found(bytes) => Self::from_key_bytes(&bytes).map(Some),
            SecretReadResult::NotFound => Ok(None),
            SecretReadResult::Denied(_)
            | SecretReadResult::TooLarge(_)
            | SecretReadResult::Failed(_) => {
                Err(crypto_err("could not read clipboard key from OS keychain"))
            }
        }
    }

    /// Reads the clipboard DEK from `host`, or generates and persists a fresh 256-bit key.
    pub(crate) fn load_or_create(host: &Arc<dyn HostServices>) -> Result<Self, Error> {
        if let Some(existing) = Self::load_existing(host)? {
            return Ok(existing);
        }
        let rng = SystemRandom::new();
        let mut raw = [0_u8; KEY_LEN];
        rng.fill(&mut raw)
            .map_err(|_| crypto_err("could not generate clipboard encryption key"))?;
        let host = Arc::clone(host);
        let key_vec = raw.to_vec();
        run_off_thread(move || host.secret_write(KEY_NAME, &key_vec))?
            .map_err(|_| crypto_err("could not save clipboard key to OS keychain"))?;
        Self::from_key_bytes(&raw)
    }

    /// Encrypts a fresh UTF-8 string into `"flash:enc:v2:<base64>"` bound to `aad`.
    /// Never skips strings that happen to begin with a ciphertext marker (used on capture/edits).
    pub(crate) fn encrypt_text_fresh(&self, plain: &str, aad: &[u8]) -> Result<String, Error> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let sealed = self.seal_raw_aad(plain.as_bytes(), aad)?;
        let mut out = String::with_capacity(TEXT_PREFIX_V2.len() + sealed.len().div_ceil(3) * 4);
        out.push_str(TEXT_PREFIX_V2);
        out.push_str(&b64_encode(&sealed));
        Ok(out)
    }

    /// Encrypts a UTF-8 string for migration; already-encrypted rows are kept as-is.
    pub(crate) fn encrypt_text_for_migration(
        &self,
        plain: &str,
        aad: &[u8],
    ) -> Result<String, Error> {
        if plain.is_empty() || is_encrypted_text(plain) {
            return Ok(plain.to_owned());
        }
        self.encrypt_text_fresh(plain, aad)
    }

    /// Legacy test helper.
    #[cfg(test)]
    pub(crate) fn encrypt_text(&self, plain: &str) -> Result<String, Error> {
        self.encrypt_text_for_migration(plain, &[])
    }

    /// Decrypts a `"flash:enc:v2:<base64>"` (AAD-bound) or legacy `"flash:enc:v1:<base64>"`
    /// string; unprefixed plaintext passes through unchanged.
    pub(crate) fn decrypt_text_aad(&self, stored: &str, aad: &[u8]) -> Result<String, Error> {
        if let Some(payload) = stored.strip_prefix(TEXT_PREFIX_V2) {
            let raw = b64_decode(payload).map_err(|_| crypto_err("corrupt encrypted clip text"))?;
            let plain = self.open_raw_aad(&raw, aad)?;
            return String::from_utf8(plain)
                .map_err(|_| crypto_err("decrypted clip text is not UTF-8"));
        }
        let Some(payload) = stored.strip_prefix(TEXT_PREFIX) else {
            return Ok(stored.to_owned());
        };
        let raw = b64_decode(payload).map_err(|_| crypto_err("corrupt encrypted clip text"))?;
        let plain = self.open_raw_aad(&raw, &[])?;
        String::from_utf8(plain).map_err(|_| crypto_err("decrypted clip text is not UTF-8"))
    }

    /// Legacy test helper.
    #[cfg(test)]
    pub(crate) fn decrypt_text(&self, stored: &str) -> Result<String, Error> {
        self.decrypt_text_aad(stored, &[])
    }

    /// Encrypts fresh binary side-file bytes with the `FLSHENC1` header; never skips plaintext
    /// bytes that happen to start with `FLSHENC1`.
    pub(crate) fn encrypt_bytes_fresh(&self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        let sealed = self.seal_raw_aad(plain, &[])?;
        let mut out = Vec::with_capacity(FILE_MAGIC.len() + sealed.len());
        out.extend_from_slice(FILE_MAGIC);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// Encrypts binary side-file bytes during migration; already-encrypted files stay as-is.
    pub(crate) fn encrypt_bytes(&self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        if is_encrypted_file(plain) {
            return Ok(plain.to_vec());
        }
        self.encrypt_bytes_fresh(plain)
    }

    /// Decrypts binary side-file bytes; files without the `FLSHENC1` header pass through unchanged.
    pub(crate) fn decrypt_bytes(&self, stored: &[u8]) -> Result<Vec<u8>, Error> {
        let Some(raw) = stored.strip_prefix(FILE_MAGIC) else {
            return Ok(stored.to_vec());
        };
        self.open_raw_aad(raw, &[])
    }

    fn seal_raw_aad(&self, plain: &[u8], aad: &[u8]) -> Result<Vec<u8>, Error> {
        let mut nonce_bytes = [0_u8; NONCE_LEN];
        self.rng
            .fill(&mut nonce_bytes)
            .map_err(|_| crypto_err("could not generate nonce"))?;
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let mut buf = Vec::with_capacity(NONCE_LEN + plain.len() + TAG_LEN);
        buf.extend_from_slice(&nonce_bytes);
        buf.extend_from_slice(plain);
        let mut body = buf.split_off(NONCE_LEN);
        self.key
            .seal_in_place_append_tag(nonce, Aad::from(aad), &mut body)
            .map_err(|_| crypto_err("encryption failed"))?;
        buf.extend_from_slice(&body);
        Ok(buf)
    }

    fn open_raw_aad(&self, raw: &[u8], aad: &[u8]) -> Result<Vec<u8>, Error> {
        if raw.len() < NONCE_LEN + TAG_LEN {
            return Err(crypto_err("encrypted clipboard payload truncated"));
        }
        let nonce_bytes: [u8; NONCE_LEN] = raw[..NONCE_LEN]
            .try_into()
            .map_err(|_| crypto_err("invalid nonce"))?;
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let mut body = raw[NONCE_LEN..].to_vec();
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(aad), &mut body)
            .map_err(|_| crypto_err("clipboard decryption authentication failed"))?;
        Ok(plain.to_vec())
    }
}

/// True when `s` carries an encrypted-column prefix.
#[must_use]
pub(crate) fn is_encrypted_text(s: &str) -> bool {
    s.starts_with(TEXT_PREFIX_V2) || s.starts_with(TEXT_PREFIX)
}

/// True when `bytes` carries the encrypted side-file magic header.
#[must_use]
pub(crate) fn is_encrypted_file(bytes: &[u8]) -> bool {
    bytes.starts_with(FILE_MAGIC)
}

/// True when any text/metadata field of `row` is encrypted on disk.
#[must_use]
pub(crate) fn row_has_encrypted_fields(row: &ClipRow) -> bool {
    is_encrypted_text(&row.text_head)
        || is_encrypted_text(&row.source_app)
        || is_encrypted_text(&row.title)
        || is_encrypted_text(&row.tags)
}

/// Decrypts a loaded [`ClipRow`] in place and recomputes its head/length/newline metrics.
/// Returns `false` when the row is encrypted and cannot be decrypted (so the caller skips it).
pub(crate) fn decrypt_clip_row(row: &mut ClipRow, cipher: Option<&ClipCipher>) -> bool {
    if !row_has_encrypted_fields(row) {
        return true;
    }
    let Some(cipher) = cipher else {
        return false;
    };
    let Ok(full_text) = cipher.decrypt_text_aad(&row.text_head, &column_aad(&row.hash, "text"))
    else {
        return false;
    };
    let Ok(source_app) =
        cipher.decrypt_text_aad(&row.source_app, &column_aad(&row.hash, "source_app"))
    else {
        return false;
    };
    let Ok(title) = cipher.decrypt_text_aad(&row.title, &column_aad(&row.hash, "title")) else {
        return false;
    };
    let Ok(tags) = cipher.decrypt_text_aad(&row.tags, &column_aad(&row.hash, "tags")) else {
        return false;
    };
    let head_limit = usize::try_from(CLIP_HEAD_CHARS).unwrap_or(4096);
    let head_end = full_text
        .char_indices()
        .nth(head_limit)
        .map_or(full_text.len(), |(idx, _)| idx);
    row.head_is_whole = head_end == full_text.len();
    row.text_bytes = u32::try_from(full_text.len()).unwrap_or(u32::MAX);
    if row.kind == ClipKind::Files as u8 {
        row.line_breaks =
            u32::try_from(full_text.bytes().filter(|&b| b == b'\n').count()).unwrap_or(u32::MAX);
    }
    full_text[..head_end].clone_into(&mut row.text_head);
    row.source_app = source_app;
    row.title = title;
    row.tags = tags;
    true
}

/// Encrypts a [`ClipPut`] and its queued [`SideFile`]s in place, suppressing FTS indexing.
/// Uses fresh encryption with row+column AAD so plaintext matching the prefix is still sealed.
pub(crate) fn encrypt_capture(
    put: &mut ClipPut,
    files: &mut [SideFile],
    cipher: &ClipCipher,
) -> Result<(), Error> {
    put.text = cipher.encrypt_text_fresh(&put.text, &column_aad(&put.hash, "text"))?;
    put.source_app =
        cipher.encrypt_text_fresh(&put.source_app, &column_aad(&put.hash, "source_app"))?;
    put.tags = cipher.encrypt_text_fresh(&put.tags, &column_aad(&put.hash, "tags"))?;
    put.fts_body = None;
    for file in files {
        file.bytes = cipher.encrypt_bytes_fresh(&file.bytes)?;
    }
    Ok(())
}

/// Encrypts one fresh column value bound to `hash` and `column`.
pub(crate) fn encrypt_column_fresh(
    cipher: &ClipCipher,
    hash: &[u8; 32],
    column: &str,
    plain: &str,
) -> Result<String, Error> {
    cipher.encrypt_text_fresh(plain, &column_aad(hash, column))
}

/// Decrypts one stored column value bound to `hash` and `column`.
pub(crate) fn decrypt_column(
    cipher: &ClipCipher,
    hash: &[u8; 32],
    column: &str,
    stored: &str,
) -> Result<String, Error> {
    cipher.decrypt_text_aad(stored, &column_aad(hash, column))
}

/// Builds the rewritten rows for migrating all stored clips to encrypted (`encrypt = true`) or
/// plaintext (`encrypt = false`).
pub(crate) fn migrate_rows(
    rows: &[ClipStoredRow],
    cipher: &ClipCipher,
    encrypt: bool,
) -> Result<Vec<ClipRewrittenRow>, Error> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if encrypt {
            out.push(ClipRewrittenRow {
                id: row.id,
                text: cipher
                    .encrypt_text_for_migration(&row.text, &column_aad(&row.hash, "text"))?,
                source_app: cipher.encrypt_text_for_migration(
                    &row.source_app,
                    &column_aad(&row.hash, "source_app"),
                )?,
                title: cipher
                    .encrypt_text_for_migration(&row.title, &column_aad(&row.hash, "title"))?,
                image_text: cipher.encrypt_text_for_migration(
                    &row.image_text,
                    &column_aad(&row.hash, "image_text"),
                )?,
                tags: cipher
                    .encrypt_text_for_migration(&row.tags, &column_aad(&row.hash, "tags"))?,
                fts_body: None,
            });
        } else {
            let text = cipher.decrypt_text_aad(&row.text, &column_aad(&row.hash, "text"))?;
            let source_app =
                cipher.decrypt_text_aad(&row.source_app, &column_aad(&row.hash, "source_app"))?;
            let title = cipher.decrypt_text_aad(&row.title, &column_aad(&row.hash, "title"))?;
            let image_text =
                cipher.decrypt_text_aad(&row.image_text, &column_aad(&row.hash, "image_text"))?;
            let tags = cipher.decrypt_text_aad(&row.tags, &column_aad(&row.hash, "tags"))?;
            let fts_body = if row.kind == ClipKind::Image as u8 {
                let ocr = if row.image_text_state == flash_store::IMAGE_TEXT_READ {
                    image_text.as_str()
                } else {
                    ""
                };
                fold_title_and_body(&title, ocr)
            } else {
                fold_title_and_body(&title, &text)
            };
            out.push(ClipRewrittenRow {
                id: row.id,
                text,
                source_app,
                title,
                image_text,
                tags,
                fts_body,
            });
        }
    }
    Ok(out)
}

/// Atomically encrypts or decrypts all side files in `<data_dir>/images` and `<data_dir>/rich`.
pub(crate) fn migrate_side_files(
    data_dir: &Path,
    cipher: &ClipCipher,
    encrypt: bool,
) -> Result<(), Error> {
    for dir in [IMAGES_DIR, RICH_DIR] {
        let Ok(entries) = std::fs::read_dir(data_dir.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"))
            {
                continue;
            }
            let bytes = std::fs::read(&path).map_err(|source| Error::Io {
                context: "reading clipboard side file for migration",
                source,
            })?;
            let transformed = if encrypt {
                if is_encrypted_file(&bytes) {
                    continue;
                }
                cipher.encrypt_bytes(&bytes)?
            } else {
                if !is_encrypted_file(&bytes) {
                    continue;
                }
                cipher.decrypt_bytes(&bytes)?
            };
            let mut tmp = path.clone().into_os_string();
            tmp.push(".tmp");
            let tmp = PathBuf::from(tmp);
            std::fs::write(&tmp, &transformed).map_err(|source| Error::Io {
                context: "writing migrated clipboard side file",
                source,
            })?;
            std::fs::rename(&tmp, &path).map_err(|source| {
                let _ = std::fs::remove_file(&tmp);
                Error::Io {
                    context: "replacing migrated clipboard side file",
                    source,
                }
            })?;
        }
    }
    Ok(())
}

/// Returns `path` directly if unencrypted, or decrypts it into an ephemeral private directory
/// owned by this core instance (wiped on shutdown).
pub(crate) fn materialize_side_file(
    path: &Path,
    cipher: Option<&ClipCipher>,
    ephemeral_dir: &Path,
) -> Option<PathBuf> {
    let bytes = std::fs::read(path).ok()?;
    if !is_encrypted_file(&bytes) {
        return Some(path.to_path_buf());
    }
    let cipher = cipher?;
    let plain = cipher.decrypt_bytes(&bytes).ok()?;
    let file_name = path.file_name()?;
    std::fs::create_dir_all(ephemeral_dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(ephemeral_dir, std::fs::Permissions::from_mode(0o700));
    }
    let dest = ephemeral_dir.join(file_name);
    let mut tmp = dest.clone().into_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, &plain).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &dest).ok()?;
    Some(dest)
}

fn run_off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    std::thread::Builder::new()
        .name("flash-clip-key".to_owned())
        .spawn(f)
        .map_err(|source| Error::Io {
            context: "spawning clipboard key thread",
            source,
        })?
        .join()
        .map_err(|_| crypto_err("clipboard key thread panicked"))
}

fn crypto_err(msg: &str) -> Error {
    Error::Io {
        context: "clipboard encryption",
        source: std::io::Error::other(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cipher_round_trips_text_and_bytes_with_random_nonces() {
        let cipher = ClipCipher::from_key_bytes(&[0x42; KEY_LEN]).unwrap();
        let a = cipher.encrypt_text("super-secret-api-token").unwrap();
        let b = cipher.encrypt_text("super-secret-api-token").unwrap();
        assert!(is_encrypted_text(&a));
        assert_ne!(a, b);
        assert!(!a.contains("super-secret"));
        assert_eq!(cipher.decrypt_text(&a).unwrap(), "super-secret-api-token");
        assert_eq!(cipher.decrypt_text(&b).unwrap(), "super-secret-api-token");
        assert_eq!(cipher.encrypt_text("").unwrap(), "");
        assert_eq!(cipher.decrypt_text("plain text").unwrap(), "plain text");

        let bin = cipher.encrypt_bytes(b"\x89PNG\r\n\x1a\nhello").unwrap();
        assert!(is_encrypted_file(&bin));
        assert_eq!(
            cipher.decrypt_bytes(&bin).unwrap(),
            b"\x89PNG\r\n\x1a\nhello"
        );
    }

    #[test]
    fn wrong_key_and_tampered_ciphertext_are_rejected() {
        let c1 = ClipCipher::from_key_bytes(&[0x11; KEY_LEN]).unwrap();
        let c2 = ClipCipher::from_key_bytes(&[0x22; KEY_LEN]).unwrap();
        let enc = c1.encrypt_text("confidential").unwrap();
        assert!(c2.decrypt_text(&enc).is_err());

        let mut raw_bin = c1.encrypt_bytes(b"png-bytes").unwrap();
        let last = raw_bin.len() - 1;
        raw_bin[last] ^= 0xFF;
        assert!(c1.decrypt_bytes(&raw_bin).is_err());
    }

    #[test]
    fn fresh_encryption_never_skips_marker_prefixed_plaintext_and_binds_aad() {
        let cipher = ClipCipher::from_key_bytes(&[0x33; KEY_LEN]).unwrap();
        let hash_a = [0xAA; 32];
        let hash_b = [0xBB; 32];
        let tricky = "flash:enc:v1:not-really-ciphertext";
        let sealed = encrypt_column_fresh(&cipher, &hash_a, "text", tricky).unwrap();
        assert_ne!(sealed, tricky);
        assert!(sealed.starts_with(TEXT_PREFIX_V2));
        assert_eq!(
            decrypt_column(&cipher, &hash_a, "text", &sealed).unwrap(),
            tricky
        );
        // Swapping ciphertext across rows or columns must fail AAD authentication.
        assert!(decrypt_column(&cipher, &hash_b, "text", &sealed).is_err());
        assert!(decrypt_column(&cipher, &hash_a, "title", &sealed).is_err());

        let tricky_bin = b"FLSHENC1raw-plaintext-bytes";
        let sealed_bin = cipher.encrypt_bytes_fresh(tricky_bin).unwrap();
        assert_ne!(sealed_bin, tricky_bin);
        assert_eq!(cipher.decrypt_bytes(&sealed_bin).unwrap(), tricky_bin);
    }
}
