//! PBKDF2-HMAC-SHA256 + ChaCha20-Poly1305 cryptography and OS Keychain passphrase storage for
//! `.flashbackup` archives.

use std::num::NonZeroU32;
use std::sync::Arc;

use flash_plugin_host::{SecretBytes, SecretString};
use flash_plugin_protocol::base64::{decode as b64_decode, encode as b64_encode};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use ring::rand::{SecureRandom, SystemRandom};

use crate::cloud::{HostServices, SecretReadResult};
use crate::error::Error;

/// Keychain / Credential Manager key storing the scheduled backup passphrase.
pub const BACKUP_PASSPHRASE_KEY: &str = "flash.backup.passphrase";
/// Production PBKDF2-HMAC-SHA256 iteration count (OWASP 2025 recommendation).
pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 600_000;
/// Minimum accepted PBKDF2 iterations on decrypt (prevents weak-KDF downgrade attacks).
pub const MIN_PBKDF2_ITERATIONS: u32 = 100_000;
/// Minimum passphrase length in UTF-8 bytes.
pub const MIN_PASSPHRASE_LEN: usize = 8;

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

/// Validates passphrase strength without ever echoing it in errors or logs.
pub fn validate_passphrase(passphrase: &str) -> Result<(), Error> {
    if passphrase.len() < MIN_PASSPHRASE_LEN {
        return Err(Error::InvalidArgument {
            what: "backup passphrase must be at least 8 characters",
        });
    }
    if passphrase.len() > 512 {
        return Err(Error::InvalidArgument {
            what: "backup passphrase exceeds 512 bytes",
        });
    }
    Ok(())
}

/// Derives a 256-bit key in volatile-zeroed [`SecretBytes`] from `passphrase` and `salt`.
pub fn derive_key(
    passphrase: &SecretString,
    salt: &[u8],
    iterations: u32,
) -> Result<SecretBytes, Error> {
    let nz = NonZeroU32::new(iterations).ok_or(Error::InvalidArgument {
        what: "invalid kdf iterations",
    })?;
    let mut out = vec![0_u8; KEY_LEN];
    pbkdf2::derive(
        PBKDF2_HMAC_SHA256,
        nz,
        salt,
        passphrase.as_str().as_bytes(),
        &mut out,
    );
    Ok(SecretBytes::from_vec(out))
}

/// Encrypts `plaintext` using PBKDF2-HMAC-SHA256 + ChaCha20-Poly1305, returning
/// `(salt_b64, nonce_b64, ciphertext_b64)`.
pub fn encrypt_payload(
    passphrase: &SecretString,
    iterations: u32,
    aad_builder: impl FnOnce(&str, &str) -> Result<Vec<u8>, Error>,
    plaintext: &[u8],
) -> Result<(String, String, String), Error> {
    let rng = SystemRandom::new();
    let mut salt = [0_u8; SALT_LEN];
    let mut nonce_bytes = [0_u8; NONCE_LEN];
    rng.fill(&mut salt).map_err(|_| Error::Internal {
        message: "random salt generation failed".to_owned(),
    })?;
    rng.fill(&mut nonce_bytes).map_err(|_| Error::Internal {
        message: "random nonce generation failed".to_owned(),
    })?;
    let salt_b64 = b64_encode(&salt);
    let nonce_b64 = b64_encode(&nonce_bytes);
    let aad_bytes = aad_builder(&salt_b64, &nonce_b64)?;

    let key_bytes = derive_key(passphrase, &salt, iterations)?;
    let unbound =
        UnboundKey::new(&CHACHA20_POLY1305, key_bytes.as_bytes()).map_err(|_| Error::Internal {
            message: "initializing backup cipher failed".to_owned(),
        })?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(aad_bytes.as_slice()), &mut in_out)
        .map_err(|_| Error::Internal {
            message: "encrypting backup payload failed".to_owned(),
        })?;
    let ciphertext_b64 = b64_encode(&in_out);
    Ok((salt_b64, nonce_b64, ciphertext_b64))
}

/// Maximum PBKDF2-HMAC-SHA256 iteration count accepted during `.flashbackup` decryption so a
/// crafted archive cannot stall the import thread indefinitely.
pub const MAX_KDF_ITERATIONS: u32 = 2_000_000;

/// Decrypts a `.flashbackup` ciphertext blob, verifying the ChaCha20-Poly1305 tag and AAD.
pub fn decrypt_payload(
    passphrase: &SecretString,
    iterations: u32,
    salt_b64: &str,
    nonce_b64: &str,
    aad_bytes: &[u8],
    ciphertext_b64: &str,
    min_iterations: u32,
) -> Result<SecretBytes, Error> {
    if iterations < min_iterations {
        return Err(Error::InvalidArgument {
            what: "backup kdf iteration count below security floor",
        });
    }
    if iterations > MAX_KDF_ITERATIONS {
        return Err(Error::InvalidArgument {
            what: "backup kdf iteration count exceeds security ceiling",
        });
    }
    let salt = b64_decode(salt_b64).map_err(|_| Error::InvalidArgument {
        what: "invalid backup salt encoding",
    })?;
    if salt.len() != SALT_LEN {
        return Err(Error::InvalidArgument {
            what: "invalid backup salt length",
        });
    }
    let nonce_raw = b64_decode(nonce_b64).map_err(|_| Error::InvalidArgument {
        what: "invalid backup nonce encoding",
    })?;
    let nonce_arr: [u8; NONCE_LEN] = nonce_raw.try_into().map_err(|_| Error::InvalidArgument {
        what: "invalid backup nonce length",
    })?;
    let mut ct = b64_decode(ciphertext_b64).map_err(|_| Error::InvalidArgument {
        what: "invalid backup ciphertext encoding",
    })?;

    let key_bytes = derive_key(passphrase, &salt, iterations)?;
    let unbound =
        UnboundKey::new(&CHACHA20_POLY1305, key_bytes.as_bytes()).map_err(|_| Error::Internal {
            message: "initializing backup cipher failed".to_owned(),
        })?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_arr);
    let plain = key
        .open_in_place(nonce, Aad::from(aad_bytes), &mut ct)
        .map_err(|_| Error::InvalidArgument {
            what: "wrong backup passphrase or corrupted archive",
        })?;
    Ok(SecretBytes::from_slice(plain))
}

/// Stores the scheduled backup passphrase in OS Keychain / Credential Manager.
pub fn save_passphrase(
    host: &Arc<dyn HostServices>,
    passphrase: &SecretString,
) -> Result<(), Error> {
    validate_passphrase(passphrase.as_str())?;
    let host = Arc::clone(host);
    let bytes = passphrase.as_str().as_bytes().to_vec();
    run_off_thread(move || host.secret_write(BACKUP_PASSPHRASE_KEY, &bytes))?.map_err(|_| {
        Error::Internal {
            message: "could not save backup passphrase to OS keychain".to_owned(),
        }
    })
}

/// Loads the scheduled backup passphrase from OS Keychain / Credential Manager, if configured.
pub fn load_saved_passphrase(host: &Arc<dyn HostServices>) -> Result<Option<SecretString>, Error> {
    let host = Arc::clone(host);
    match run_off_thread(move || host.secret_read(BACKUP_PASSPHRASE_KEY))? {
        SecretReadResult::Found(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| Error::Internal {
                message: "stored backup passphrase is not UTF-8".to_owned(),
            })?;
            Ok(Some(SecretString::from_string(text)))
        }
        SecretReadResult::NotFound => Ok(None),
        SecretReadResult::Denied(_)
        | SecretReadResult::TooLarge(_)
        | SecretReadResult::Failed(_) => Err(Error::Internal {
            message: "could not read backup passphrase from OS keychain".to_owned(),
        }),
    }
}

/// Deletes any saved scheduled backup passphrase from OS Keychain / Credential Manager.
pub fn delete_saved_passphrase(host: &Arc<dyn HostServices>) -> Result<(), Error> {
    let host = Arc::clone(host);
    run_off_thread(move || host.secret_delete(BACKUP_PASSPHRASE_KEY))?.map_err(|_| {
        Error::Internal {
            message: "could not delete backup passphrase from OS keychain".to_owned(),
        }
    })
}

/// Checks whether a scheduled backup passphrase is stored in OS Keychain without exposing it.
pub fn has_saved_passphrase(host: &Arc<dyn HostServices>) -> bool {
    matches!(load_saved_passphrase(host), Ok(Some(_)))
}

fn run_off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    std::thread::Builder::new()
        .name("flash-backup-keychain".to_owned())
        .spawn(f)
        .map_err(|source| Error::Io {
            context: "spawning backup keychain helper",
            source,
        })?
        .join()
        .map_err(|_| Error::Internal {
            message: "backup keychain helper panicked".to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypt_payload_rejects_iterations_above_security_ceiling() {
        let pass = SecretString::from_string("correct-horse-battery-staple".to_owned());
        let err = decrypt_payload(
            &pass,
            MAX_KDF_ITERATIONS + 1,
            "AAAAAAAAAAAAAAAAAAAAAA==",
            "AAAAAAAAAAAAAAAA",
            b"aad",
            "AAAAAAAAAAAAAAAAAAAAAA==",
            100_000,
        )
        .unwrap_err();
        assert!(err.to_string().contains("ceiling"));
    }
}
