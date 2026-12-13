//! Safe container extraction for ZIP (Stored + Deflate), gzip, and encrypted JSON envelopes.
//!
//! Enforces ZIP-slip rejection via [`crate::plugins::archive_inspector::parser::validate_entry_path`],
//! entry caps, 32 MiB total decompressed byte caps, and `ring` AEAD decryption.

use std::num::NonZeroU32;

use flash_plugin_host::SecretString;
use flash_plugin_protocol::base64::decode as b64_decode;
use ring::aead::{AES_256_GCM, Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use serde::Deserialize;

use super::inflate::{crc32_ieee, gunzip, inflate_raw};
use super::{MAX_ARCHIVE_ENTRIES, MAX_DECOMPRESSED_BYTES};
use crate::encrypted_backup::{ENCRYPTED_BACKUP_FORMAT, open_backup_json};
use crate::error::Error;
use crate::plugins::archive_inspector::parser::validate_entry_path;

const ZIP_EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
const ZIP_CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
const ZIP_LFH_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];

/// One safely extracted archive entry (relative normalized path + bytes).
#[derive(Debug, Clone)]
pub struct ExtractedEntry {
    /// Sanitized relative path using forward slashes.
    pub name: String,
    /// Raw entry payload bytes.
    pub bytes: Vec<u8>,
}

/// Result of unwrapping a raw migrator payload.
#[derive(Debug, Clone)]
pub enum UnwrappedInput {
    /// Single raw document payload (plain JSON, CSV, or gunzipped/decrypted bytes).
    Single {
        /// Document bytes.
        bytes: Vec<u8>,
        /// True when decrypted from a Flash `.flashbackup` archive.
        from_flash_backup: bool,
    },
    /// Extracted ZIP archive entries plus any non-fatal entry warnings (e.g., skipped unsafe paths).
    Zip {
        /// Validated entries extracted from the ZIP container.
        entries: Vec<ExtractedEntry>,
        /// Warnings for skipped unsafe/unsupported entries.
        warnings: Vec<String>,
    },
    /// Input is an encrypted archive and the caller omitted `passphrase`.
    NeedsPassphrase {
        /// Hint for whether this is a `.flashbackup` or external encrypted envelope.
        is_flash_backup: bool,
    },
}

#[derive(Deserialize)]
struct GenericEncryptedEnvelope {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    encrypted: bool,
    #[serde(default)]
    cipher: Option<String>,
    #[serde(default)]
    iterations: Option<u32>,
    #[serde(default)]
    salt: Option<String>,
    #[serde(default)]
    nonce: Option<String>,
    #[serde(default)]
    ciphertext: Option<String>,
}

/// Unwraps ZIP, gzip, or encrypted envelopes into either a single document or ZIP entries.
pub fn unwrap_input(bytes: &[u8], passphrase: Option<&str>) -> Result<UnwrappedInput, Error> {
    if bytes.is_empty() {
        return Err(Error::InvalidArgument {
            what: "empty migration input",
        });
    }
    if bytes.len() >= 18 && bytes[0] == 0x1F && bytes[1] == 0x8B {
        let inflated = gunzip(bytes, MAX_DECOMPRESSED_BYTES)?;
        if let Some(env) = detect_encrypted_envelope(&inflated) {
            return decrypt_envelope(&inflated, &env, passphrase);
        }
        return Ok(UnwrappedInput::Single {
            bytes: inflated,
            from_flash_backup: false,
        });
    }
    if is_zip_bytes(bytes) {
        let (entries, warnings) = extract_zip(bytes)?;
        return Ok(UnwrappedInput::Zip { entries, warnings });
    }
    if let Some(env) = detect_encrypted_envelope(bytes) {
        return decrypt_envelope(bytes, &env, passphrase);
    }
    Ok(UnwrappedInput::Single {
        bytes: bytes.to_vec(),
        from_flash_backup: false,
    })
}

fn is_zip_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 22 && (bytes.starts_with(&ZIP_LFH_SIG) || find_zip_eocd(bytes).is_some())
}

fn detect_encrypted_envelope(bytes: &[u8]) -> Option<GenericEncryptedEnvelope> {
    let text = std::str::from_utf8(bytes).ok()?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    if !trimmed.starts_with('{') {
        return None;
    }
    let env: GenericEncryptedEnvelope = serde_json::from_str(trimmed).ok()?;
    let is_flash = env.format.as_deref() == Some(ENCRYPTED_BACKUP_FORMAT);
    let is_generic = env.encrypted && env.ciphertext.is_some();
    (is_flash || is_generic).then_some(env)
}

fn decrypt_envelope(
    raw_bytes: &[u8],
    env: &GenericEncryptedEnvelope,
    passphrase: Option<&str>,
) -> Result<UnwrappedInput, Error> {
    let is_flash = env.format.as_deref() == Some(ENCRYPTED_BACKUP_FORMAT);
    let Some(pass) = passphrase.filter(|p| !p.is_empty()) else {
        return Ok(UnwrappedInput::NeedsPassphrase {
            is_flash_backup: is_flash,
        });
    };
    if is_flash {
        let secret = SecretString::from(pass.to_owned());
        let payload = open_backup_json(raw_bytes, &secret)?;
        let serialized = serde_json::to_vec(&payload).map_err(|_| Error::Internal {
            message: "failed to serialize decrypted backup payload".to_owned(),
        })?;
        return Ok(UnwrappedInput::Single {
            bytes: serialized,
            from_flash_backup: true,
        });
    }
    decrypt_generic_envelope(env, pass)
}

fn decrypt_generic_envelope(
    env: &GenericEncryptedEnvelope,
    pass: &str,
) -> Result<UnwrappedInput, Error> {
    let salt_b64 = env.salt.as_deref().ok_or(Error::InvalidArgument {
        what: "encrypted archive missing salt",
    })?;
    let nonce_b64 = env.nonce.as_deref().ok_or(Error::InvalidArgument {
        what: "encrypted archive missing nonce",
    })?;
    let ct_b64 = env.ciphertext.as_deref().ok_or(Error::InvalidArgument {
        what: "encrypted archive missing ciphertext",
    })?;
    let salt = b64_decode(salt_b64).map_err(|_| Error::InvalidArgument {
        what: "invalid encrypted archive salt",
    })?;
    let nonce_bytes = b64_decode(nonce_b64).map_err(|_| Error::InvalidArgument {
        what: "invalid encrypted archive nonce",
    })?;
    let mut ct = b64_decode(ct_b64).map_err(|_| Error::InvalidArgument {
        what: "invalid encrypted archive ciphertext",
    })?;
    if nonce_bytes.len() != 12 {
        return Err(Error::InvalidArgument {
            what: "invalid encrypted archive nonce length",
        });
    }
    let iterations = env.iterations.unwrap_or(100_000);
    if !(1_000..=2_000_000).contains(&iterations) {
        return Err(Error::InvalidArgument {
            what: "invalid encrypted archive kdf iterations",
        });
    }
    let nz = NonZeroU32::new(iterations).ok_or(Error::InvalidArgument {
        what: "invalid encrypted archive kdf iterations",
    })?;
    let mut key_bytes = [0_u8; 32];
    pbkdf2::derive(
        PBKDF2_HMAC_SHA256,
        nz,
        &salt,
        pass.as_bytes(),
        &mut key_bytes,
    );

    let cipher_name = env
        .cipher
        .as_deref()
        .unwrap_or("aes-256-gcm")
        .to_ascii_lowercase();
    let algo = match cipher_name.as_str() {
        "aes-256-gcm" | "aes256gcm" => &AES_256_GCM,
        "chacha20-poly1305" | "chacha20poly1305" => &CHACHA20_POLY1305,
        _ => {
            return Err(Error::InvalidArgument {
                what: "unsupported encrypted archive cipher",
            });
        }
    };
    let unbound = UnboundKey::new(algo, &key_bytes).map_err(|_| Error::Internal {
        message: "cipher key initialization failed".to_owned(),
    })?;
    let key = LessSafeKey::new(unbound);
    let nonce =
        Nonce::try_assume_unique_for_key(&nonce_bytes).map_err(|_| Error::InvalidArgument {
            what: "invalid encrypted archive nonce",
        })?;
    let plaintext = key
        .open_in_place(nonce, Aad::empty(), &mut ct)
        .map_err(|_| Error::InvalidArgument {
            what: "invalid passphrase or corrupted encrypted archive",
        })?
        .to_vec();
    if plaintext.len() > MAX_DECOMPRESSED_BYTES {
        return Err(Error::InvalidArgument {
            what: "decrypted archive exceeds 32 MiB safety cap",
        });
    }
    let final_bytes = if plaintext.len() >= 18 && plaintext[0] == 0x1F && plaintext[1] == 0x8B {
        gunzip(&plaintext, MAX_DECOMPRESSED_BYTES)?
    } else {
        plaintext
    };
    Ok(UnwrappedInput::Single {
        bytes: final_bytes,
        from_flash_backup: false,
    })
}

/// Extracts Stored (0) and Deflate (8) entries from a ZIP buffer with strict ZIP-slip and size guards.
pub fn extract_zip(bytes: &[u8]) -> Result<(Vec<ExtractedEntry>, Vec<String>), Error> {
    let eocd_pos = find_zip_eocd(bytes).ok_or(Error::InvalidArgument {
        what: "invalid zip archive",
    })?;
    let total_entries = usize::from(read_u16_le(bytes, eocd_pos + 10)?);
    let cd_size = usize::try_from(read_u32_le(bytes, eocd_pos + 12)?).unwrap_or(usize::MAX);
    let cd_offset = usize::try_from(read_u32_le(bytes, eocd_pos + 16)?).unwrap_or(usize::MAX);

    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= bytes.len())
        .ok_or(Error::InvalidArgument {
            what: "corrupt zip central directory",
        })?;
    if total_entries > MAX_ARCHIVE_ENTRIES {
        return Err(Error::InvalidArgument {
            what: "zip archive exceeds 2000 entry safety limit",
        });
    }

    let mut entries = Vec::with_capacity(total_entries);
    let mut warnings = Vec::new();
    let mut total_uncompressed = 0_usize;
    let mut pos = cd_offset;

    for _ in 0..total_entries {
        pos = extract_one_zip_entry(
            bytes,
            pos,
            cd_end,
            &mut total_uncompressed,
            &mut entries,
            &mut warnings,
        )?;
    }
    Ok((entries, warnings))
}

fn extract_one_zip_entry(
    bytes: &[u8],
    pos: usize,
    cd_end: usize,
    total_uncompressed: &mut usize,
    entries: &mut Vec<ExtractedEntry>,
    warnings: &mut Vec<String>,
) -> Result<usize, Error> {
    if pos + 46 > cd_end || bytes[pos..pos + 4] != ZIP_CD_SIG {
        return Err(Error::InvalidArgument {
            what: "corrupt zip central directory entry",
        });
    }
    let method = read_u16_le(bytes, pos + 10)?;
    let expected_crc = read_u32_le(bytes, pos + 16)?;
    let comp_size = usize::try_from(read_u32_le(bytes, pos + 20)?).unwrap_or(usize::MAX);
    let uncomp_size = usize::try_from(read_u32_le(bytes, pos + 24)?).unwrap_or(usize::MAX);
    let name_len = usize::from(read_u16_le(bytes, pos + 28)?);
    let extra_len = usize::from(read_u16_le(bytes, pos + 30)?);
    let comment_len = usize::from(read_u16_le(bytes, pos + 32)?);
    let ext_attr = read_u32_le(bytes, pos + 38)?;
    let lfh_offset = usize::try_from(read_u32_le(bytes, pos + 42)?).unwrap_or(usize::MAX);

    let name_start = pos + 46;
    let name_end = name_start + name_len;
    let next_pos = name_end
        .checked_add(extra_len)
        .and_then(|v| v.checked_add(comment_len))
        .filter(|&v| v <= cd_end)
        .ok_or(Error::InvalidArgument {
            what: "truncated zip central directory entry",
        })?;
    let raw_name = String::from_utf8_lossy(&bytes[name_start..name_end]).into_owned();

    let unix_mode = (ext_attr >> 16) & 0xF000;
    if unix_mode == 0xA000 {
        warnings.push("Skipped symlink entry in ZIP archive".to_owned());
        return Ok(next_pos);
    }
    if raw_name.ends_with('/') || raw_name.ends_with('\\') {
        return Ok(next_pos);
    }
    let Ok(clean) = validate_entry_path(&raw_name) else {
        warnings.push("Skipped unsafe path entry in ZIP archive".to_owned());
        return Ok(next_pos);
    };
    let clean_path = clean.to_string_lossy().replace('\\', "/");
    if uncomp_size > MAX_DECOMPRESSED_BYTES
        || total_uncompressed.saturating_add(uncomp_size) > MAX_DECOMPRESSED_BYTES
    {
        return Err(Error::InvalidArgument {
            what: "decompressed zip archive exceeds 32 MiB safety cap",
        });
    }

    let payload = slice_zip_payload(bytes, lfh_offset, comp_size)?;
    let remaining_budget = MAX_DECOMPRESSED_BYTES.saturating_sub(*total_uncompressed);
    let extracted = match method {
        0 => {
            if payload.len() > remaining_budget {
                return Err(Error::InvalidArgument {
                    what: "decompressed zip archive exceeds 32 MiB safety cap",
                });
            }
            payload.to_vec()
        }
        8 => inflate_raw(payload, remaining_budget)?,
        _ => {
            warnings.push(format!(
                "Skipped unsupported ZIP compression method {method}"
            ));
            return Ok(next_pos);
        }
    };
    if crc32_ieee(&extracted) != expected_crc {
        return Err(Error::InvalidArgument {
            what: "zip entry crc mismatch",
        });
    }
    *total_uncompressed = total_uncompressed.saturating_add(extracted.len());
    entries.push(ExtractedEntry {
        name: clean_path,
        bytes: extracted,
    });
    Ok(next_pos)
}

fn slice_zip_payload(bytes: &[u8], lfh_offset: usize, comp_size: usize) -> Result<&[u8], Error> {
    if lfh_offset.saturating_add(30) > bytes.len()
        || bytes[lfh_offset..lfh_offset + 4] != ZIP_LFH_SIG
    {
        return Err(Error::InvalidArgument {
            what: "corrupt zip local file header",
        });
    }
    let lfh_name_len = usize::from(read_u16_le(bytes, lfh_offset + 26)?);
    let lfh_extra_len = usize::from(read_u16_le(bytes, lfh_offset + 28)?);
    let data_start = lfh_offset
        .checked_add(30)
        .and_then(|v| v.checked_add(lfh_name_len))
        .and_then(|v| v.checked_add(lfh_extra_len))
        .ok_or(Error::InvalidArgument {
            what: "corrupt zip data offset",
        })?;
    let data_end = data_start
        .checked_add(comp_size)
        .filter(|&e| e <= bytes.len())
        .ok_or(Error::InvalidArgument {
            what: "truncated zip entry payload",
        })?;
    Ok(&bytes[data_start..data_end])
}

fn find_zip_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min_pos = bytes.len().saturating_sub(22 + 65_535);
    let mut pos = bytes.len() - 22;
    loop {
        if bytes[pos..pos + 4] == ZIP_EOCD_SIG {
            let comment_len = usize::from(u16::from_le_bytes([bytes[pos + 20], bytes[pos + 21]]));
            if pos + 22 + comment_len == bytes.len() {
                return Some(pos);
            }
        }
        if pos == min_pos {
            break;
        }
        pos -= 1;
    }
    None
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or(Error::InvalidArgument {
            what: "truncated zip header",
        })?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or(Error::InvalidArgument {
            what: "truncated zip header",
        })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
