//! Chunked keychain storage for OAuth refresh and long-lived tokens via `HostServices`.
//!
//! Access tokens are NEVER stored here (RAM only). Values up to `SECRET_VALUE_BYTES` (2048 B)
//! occupy one atomic keychain item; longer values split into up to `GRANT_CHUNKS_MAX` (4) items
//! with a BLAKE3 integrity digest in the head item.

use std::fmt;

use flash_plugin_host::{SecretBytes, SecretString};
use serde::{Deserialize, Serialize};

use crate::cloud::{HostServices, HostStatus, SECRET_VALUE_BYTES, SecretReadResult};

use super::outcome::GrantError;

/// Maximum keychain items per grant (4 * 2048 = 8192 B total).
pub const GRANT_CHUNKS_MAX: usize = 4;
/// Maximum stored token string length in bytes (fits 4 chunks with JSON + head digest overhead).
pub const STORED_TOKEN_BYTES: usize = 7936;
/// Key prefix for grant items in the OS keychain.
pub const GRANT_KEY_PREFIX: &str = "oauth-grant ";
/// Token payload schema version.
const TOKEN_VALUE_VERSION: u32 = 1;
/// Delimiter between the chunked head metadata JSON line and the first slice of payload bytes.
const CHUNK_HEAD_SEP: u8 = b'\n';

/// Secret token persisted in the OS keychain for a grant (never an access token).
///
/// Backed by [`SecretString`] so token bytes are volatile-zeroed on drop.
#[derive(Clone, PartialEq, Eq)]
pub enum TokenValue {
    /// Refresh token used to obtain short-lived access tokens.
    Refresh(SecretString),
    /// Long-lived token issued by providers without refresh tokens (such as GitHub OAuth apps).
    LongLived(SecretString),
}

impl fmt::Debug for TokenValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refresh(_) => f.debug_tuple("TokenValue::Refresh").field(&"***").finish(),
            Self::LongLived(_) => f
                .debug_tuple("TokenValue::LongLived")
                .field(&"***")
                .finish(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct StoredPayload {
    v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh: Option<SecretString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    long_lived: Option<SecretString>,
}

#[derive(Serialize, Deserialize)]
struct ChunkHeadMeta {
    v: u32,
    chunks: usize,
    digest: String,
}

/// Returns the keychain key for `grant_id` and 1-based `chunk` (`1` = head, `2..=4` = tail parts).
#[must_use]
pub fn grant_key(grant_id: &str, chunk: usize) -> String {
    if chunk <= 1 {
        format!("{GRANT_KEY_PREFIX}{grant_id}")
    } else {
        format!("{GRANT_KEY_PREFIX}{grant_id}#{chunk}")
    }
}

/// Serializes and writes `value` to `host` under `grant_id`, splitting across up to
/// [`GRANT_CHUNKS_MAX`] items when longer than `SECRET_VALUE_BYTES`.
///
/// Write order: tail chunks `n..=2`, then head chunk `1`, then delete unused tail chunks
/// `(n + 1)..=4`.
pub fn write_token(
    host: &dyn HostServices,
    grant_id: &str,
    value: &TokenValue,
) -> Result<usize, GrantError> {
    let payload = match value {
        TokenValue::Refresh(tok) => {
            if tok.is_empty() || tok.len() > STORED_TOKEN_BYTES {
                return Err(GrantError::SecretStore(0));
            }
            StoredPayload {
                v: TOKEN_VALUE_VERSION,
                refresh: Some(tok.clone()),
                long_lived: None,
            }
        }
        TokenValue::LongLived(tok) => {
            if tok.is_empty() || tok.len() > STORED_TOKEN_BYTES {
                return Err(GrantError::SecretStore(0));
            }
            StoredPayload {
                v: TOKEN_VALUE_VERSION,
                refresh: None,
                long_lived: Some(tok.clone()),
            }
        }
    };
    let raw = SecretBytes::from_vec(
        serde_json::to_vec(&payload).map_err(|_| GrantError::SecretStore(0))?,
    );
    if raw.len() <= SECRET_VALUE_BYTES {
        host.secret_write(&grant_key(grant_id, 1), &raw)
            .map_err(|(_, os)| GrantError::SecretStore(os))?;
        for stale in 2..=GRANT_CHUNKS_MAX {
            let _ = host.secret_delete(&grant_key(grant_id, stale));
        }
        return Ok(1);
    }

    let chunks = build_chunks(&raw)?;
    let count = chunks.len();
    for idx in (1..count).rev() {
        host.secret_write(&grant_key(grant_id, idx + 1), &chunks[idx])
            .map_err(|(_, os)| GrantError::SecretStore(os))?;
    }
    host.secret_write(&grant_key(grant_id, 1), &chunks[0])
        .map_err(|(_, os)| GrantError::SecretStore(os))?;
    for stale in (count + 1)..=GRANT_CHUNKS_MAX {
        let _ = host.secret_delete(&grant_key(grant_id, stale));
    }
    Ok(count)
}

/// Reads and verifies `grant_id`'s token value from `host`.
///
/// Missing items or a broken chunk set/digest return [`GrantError::Expired`]; keychain
/// denial/failure returns [`GrantError::SecretStore`].
pub fn read_token(host: &dyn HostServices, grant_id: &str) -> Result<TokenValue, GrantError> {
    let head = match host.secret_read(&grant_key(grant_id, 1)) {
        SecretReadResult::Found(bytes) => SecretBytes::from_vec(bytes),
        SecretReadResult::NotFound => return Err(GrantError::Expired),
        SecretReadResult::Denied(os)
        | SecretReadResult::TooLarge(os)
        | SecretReadResult::Failed(os) => return Err(GrantError::SecretStore(os)),
    };

    let full = if let Some(sep_pos) = head.iter().position(|&b| b == CHUNK_HEAD_SEP) {
        reassemble_chunks(host, grant_id, &head[..sep_pos], &head[sep_pos + 1..])?
    } else {
        head
    };

    let payload: StoredPayload = serde_json::from_slice(&full).map_err(|_| GrantError::Expired)?;
    if payload.v != TOKEN_VALUE_VERSION {
        return Err(GrantError::Expired);
    }
    match (payload.refresh, payload.long_lived) {
        (Some(r), None) if !r.is_empty() => Ok(TokenValue::Refresh(r)),
        (None, Some(l)) if !l.is_empty() => Ok(TokenValue::LongLived(l)),
        _ => Err(GrantError::Expired),
    }
}

/// Deletes the head item first, then parts 2 through 4 (`NOT_FOUND` is treated as OK).
pub fn delete_token(host: &dyn HostServices, grant_id: &str) -> Result<(), GrantError> {
    let mut first_err: Option<i32> = None;
    for chunk in 1..=GRANT_CHUNKS_MAX {
        if let Err((status, os)) = host.secret_delete(&grant_key(grant_id, chunk))
            && status != HostStatus::NotFound
            && first_err.is_none()
        {
            first_err = Some(os);
        }
    }
    if let Some(os) = first_err {
        Err(GrantError::SecretStore(os))
    } else {
        Ok(())
    }
}

fn build_chunks(raw: &[u8]) -> Result<Vec<SecretBytes>, GrantError> {
    let digest = blake3::hash(raw).to_hex().to_string();
    for total in 2..=GRANT_CHUNKS_MAX {
        let meta = ChunkHeadMeta {
            v: TOKEN_VALUE_VERSION,
            chunks: total,
            digest: digest.clone(),
        };
        let mut header = serde_json::to_vec(&meta).map_err(|_| GrantError::SecretStore(0))?;
        header.push(CHUNK_HEAD_SEP);
        let head_cap = SECRET_VALUE_BYTES.saturating_sub(header.len());
        let tail_cap = (total - 1) * SECRET_VALUE_BYTES;
        if raw.len() <= head_cap + tail_cap {
            let head_take = raw.len().min(head_cap);
            let mut head_chunk = Vec::with_capacity(header.len() + head_take);
            head_chunk.extend_from_slice(&header);
            head_chunk.extend_from_slice(&raw[..head_take]);
            let mut out = Vec::with_capacity(total);
            out.push(SecretBytes::from_vec(head_chunk));
            let mut offset = head_take;
            while offset < raw.len() {
                let end = (offset + SECRET_VALUE_BYTES).min(raw.len());
                out.push(SecretBytes::from_slice(&raw[offset..end]));
                offset = end;
            }
            if out.len() == total {
                return Ok(out);
            }
        }
    }
    Err(GrantError::SecretStore(0))
}

fn reassemble_chunks(
    host: &dyn HostServices,
    grant_id: &str,
    meta_bytes: &[u8],
    first_part: &[u8],
) -> Result<SecretBytes, GrantError> {
    let meta: ChunkHeadMeta =
        serde_json::from_slice(meta_bytes).map_err(|_| GrantError::Expired)?;
    if meta.v != TOKEN_VALUE_VERSION || !(2..=GRANT_CHUNKS_MAX).contains(&meta.chunks) {
        return Err(GrantError::Expired);
    }
    let cap = meta.chunks * SECRET_VALUE_BYTES;
    let mut assembled = SecretBytes::with_capacity(cap);
    assembled.push_capped(first_part, cap);
    for chunk in 2..=meta.chunks {
        match host.secret_read(&grant_key(grant_id, chunk)) {
            SecretReadResult::Found(raw_bytes) => {
                let part = SecretBytes::from_vec(raw_bytes);
                assembled.push_capped(&part, cap);
            }
            SecretReadResult::NotFound => return Err(GrantError::Expired),
            SecretReadResult::Denied(os)
            | SecretReadResult::TooLarge(os)
            | SecretReadResult::Failed(os) => return Err(GrantError::SecretStore(os)),
        }
    }
    let actual_digest = blake3::hash(&assembled).to_hex().to_string();
    if actual_digest != meta.digest {
        return Err(GrantError::Expired);
    }
    Ok(assembled)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct RecordingHost {
        items: Mutex<HashMap<String, Vec<u8>>>,
        writes: Mutex<Vec<String>>,
        deletes: Mutex<Vec<String>>,
        fail_on_key: Mutex<Option<String>>,
    }

    impl HostServices for RecordingHost {
        fn secret_read(&self, key: &str) -> SecretReadResult {
            let map = self.items.lock().expect("lock");
            match map.get(key) {
                Some(v) => SecretReadResult::Found(v.clone()),
                None => SecretReadResult::NotFound,
            }
        }
        fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
            if value.len() > SECRET_VALUE_BYTES {
                return Err((HostStatus::TooLarge, -1));
            }
            if self.fail_on_key.lock().expect("lock").as_deref() == Some(key) {
                return Err((HostStatus::Failed, -99));
            }
            self.writes.lock().expect("lock").push(key.to_owned());
            self.items
                .lock()
                .expect("lock")
                .insert(key.to_owned(), value.to_vec());
            Ok(())
        }
        fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
            self.deletes.lock().expect("lock").push(key.to_owned());
            self.items.lock().expect("lock").remove(key);
            Ok(())
        }
        fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
            Ok(String::new())
        }
    }

    #[test]
    fn round_trips_single_and_multi_chunk_values() {
        let host = RecordingHost::default();
        for len in [100, 2000, 2049, 5000, STORED_TOKEN_BYTES] {
            let tok = SecretString::from_string("a".repeat(len));
            let chunks =
                write_token(&host, "g1", &TokenValue::Refresh(tok.clone())).expect("write");
            if len <= 2000 {
                assert_eq!(chunks, 1);
            } else {
                assert!((2..=GRANT_CHUNKS_MAX).contains(&chunks));
            }
            assert_eq!(read_token(&host, "g1"), Ok(TokenValue::Refresh(tok)));
        }
    }

    #[test]
    fn rejects_token_over_stored_cap() {
        let host = RecordingHost::default();
        let huge = SecretString::from_string("x".repeat(STORED_TOKEN_BYTES + 1));
        assert!(matches!(
            write_token(&host, "g1", &TokenValue::Refresh(huge)),
            Err(GrantError::SecretStore(_))
        ));
    }

    #[test]
    fn torn_write_before_head_reads_expired_never_mixed() {
        let host = RecordingHost::default();
        let old = SecretString::from_string("o".repeat(5000));
        write_token(&host, "g1", &TokenValue::Refresh(old)).expect("old write");

        *host.fail_on_key.lock().expect("lock") = Some(grant_key("g1", 1));
        let new = SecretString::from_string("n".repeat(5000));
        assert!(write_token(&host, "g1", &TokenValue::Refresh(new)).is_err());

        // Tail chunks were updated but head was not -> digest mismatch -> Expired.
        assert_eq!(read_token(&host, "g1"), Err(GrantError::Expired));
    }

    #[test]
    fn shrinking_value_deletes_stale_chunks_and_delete_order_is_head_first() {
        let host = RecordingHost::default();
        write_token(
            &host,
            "g1",
            &TokenValue::Refresh(SecretString::from_string("a".repeat(5000))),
        )
        .expect("3 chunks");
        assert!(
            host.items
                .lock()
                .expect("lock")
                .contains_key(&grant_key("g1", 3))
        );

        host.deletes.lock().expect("lock").clear();
        write_token(
            &host,
            "g1",
            &TokenValue::Refresh(SecretString::from_text("short")),
        )
        .expect("1 chunk");
        assert!(
            !host
                .items
                .lock()
                .expect("lock")
                .contains_key(&grant_key("g1", 2))
        );
        assert!(
            !host
                .items
                .lock()
                .expect("lock")
                .contains_key(&grant_key("g1", 3))
        );

        host.deletes.lock().expect("lock").clear();
        delete_token(&host, "g1").expect("delete");
        assert_eq!(
            *host.deletes.lock().expect("lock"),
            vec![
                grant_key("g1", 1),
                grant_key("g1", 2),
                grant_key("g1", 3),
                grant_key("g1", 4),
            ]
        );
    }

    #[test]
    fn token_value_debug_redacts_secret() {
        let v = TokenValue::Refresh(SecretString::from_text("super-secret-refresh"));
        let dbg = format!("{v:?}");
        assert!(!dbg.contains("super-secret-refresh"));
        assert!(dbg.contains("***"));
    }
}
