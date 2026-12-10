//! Signed store index envelope, verifier, and signer.
//!
//! Format (UTF-8 LF-terminated header lines with raw length-prefixed payloads):
//! ```text
//! flash-index 1
//! cert <n>
//! <exactly n bytes: key certificate JSON>
//! cert-sig <128 lowercase hex: root key Ed25519 signature>
//! index-sig <128 lowercase hex: online key Ed25519 signature>
//! index <m>
//! <exactly m bytes: index JSON, followed immediately by EOF>
//! ```
//!
//! Both payloads are signed over their `DSSEv1` pre-authentication encoding (PAE) and verified as
//! raw bytes before any JSON parsing occurs.

use std::fmt;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

use ring::digest;
use ring::signature::{ED25519, Ed25519KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

/// Envelope format magic header line.
pub const HEADER_MAGIC: &str = "flash-index 1";
/// DSSE payload type for the online signing key certificate.
pub const CERT_PAYLOAD_TYPE: &str = "application/vnd.flash.key-cert+json";
/// DSSE payload type for the store index body.
pub const INDEX_PAYLOAD_TYPE: &str = "application/vnd.flash.index+json";
/// Maximum byte length of the raw key certificate payload.
pub const INDEX_CERT_BYTES: usize = 1024;
/// Maximum byte length of the raw index payload.
pub const INDEX_BYTES: usize = 8 * 1024 * 1024;
/// Maximum validity window of a signed index in seconds (7 days).
pub const INDEX_LIFETIME_SECS: i64 = 7 * 86_400;
/// Maximum validity window of an online key certificate in seconds (90 days).
pub const CERT_MAX_LIFETIME_SECS: i64 = 90 * 86_400;

const MAX_LENGTH_DIGITS: usize = 8;
const SIG_HEX_LEN: usize = 128;
const PUBKEY_HEX_LEN: usize = 64;

#[cfg(test)]
static PARSE_CALLS: AtomicUsize = AtomicUsize::new(0);

/// Persisted anti-rollback and conflict-detection state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrustState {
    /// Highest accepted online key certificate serial.
    pub highest_cert_serial: u64,
    /// Highest accepted index version.
    pub highest_index_version: u64,
    /// SHA-256 digest of the index bytes at `highest_index_version`.
    pub index_sha256: Option<[u8; 32]>,
}

/// Verified online signing key certificate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct KeyCert {
    /// Monotonically increasing certificate serial (>= 1).
    pub serial: u64,
    /// 64 lowercase hex characters encoding the 32-byte Ed25519 public key.
    pub key: String,
    /// Expiration timestamp in Unix seconds.
    pub not_after: i64,
}

/// Common header fields of the store index JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexHead {
    /// Monotonically increasing index version (>= 1).
    pub version: u64,
    /// Expiration timestamp in Unix seconds.
    pub expires: i64,
}

/// Output of a successful verification, borrowing the verified index bytes directly from input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified<'a> {
    /// Verified online signing key certificate.
    pub cert: KeyCert,
    /// Parsed index header.
    pub head: IndexHead,
    /// Raw verified index bytes, sliced directly from the input buffer.
    pub index_bytes: &'a [u8],
}

/// Why a signed index file was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexRejected {
    /// Envelope syntax, size cap, hex encoding, trailing bytes, or JSON schema is invalid.
    Malformed,
    /// Certificate signature did not verify under any pinned root key.
    BadCertSignature,
    /// Certificate serial is lower than the persisted highest serial.
    CertRolledBack,
    /// Certificate has expired (`now >= notAfter`).
    CertExpired,
    /// Index signature did not verify under the certified online key.
    BadIndexSignature,
    /// Index version is lower than the persisted highest version.
    IndexRolledBack,
    /// Index version equals the persisted version but has different bytes.
    ConflictingIndex,
    /// Index has expired (`now >= expires`).
    IndexExpired,
    /// Index expiry exceeds `now + 7 days` or exceeds the certificate's `notAfter`.
    IndexLifetimeTooLong,
}

impl fmt::Display for IndexRejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IndexRejected::Malformed => f.write_str("malformed signed index envelope"),
            IndexRejected::BadCertSignature => f.write_str("invalid certificate signature"),
            IndexRejected::CertRolledBack => f.write_str("certificate serial rolled back"),
            IndexRejected::CertExpired => f.write_str("certificate expired"),
            IndexRejected::BadIndexSignature => f.write_str("invalid index signature"),
            IndexRejected::IndexRolledBack => f.write_str("index version rolled back"),
            IndexRejected::ConflictingIndex => f.write_str("conflicting bytes for index version"),
            IndexRejected::IndexExpired => f.write_str("index expired"),
            IndexRejected::IndexLifetimeTooLong => f.write_str("index lifetime exceeds policy"),
        }
    }
}

impl std::error::Error for IndexRejected {}

/// Builds the `DSSEv1` pre-authentication encoding:
/// `"DSSEv1" SP LEN(type) SP type SP LEN(body) SP body`.
#[must_use]
pub fn pae(payload_type: &str, body: &[u8]) -> Vec<u8> {
    let type_len = payload_type.len().to_string();
    let body_len = body.len().to_string();
    let cap = 7 + type_len.len() + 1 + payload_type.len() + 1 + body_len.len() + 1 + body.len();
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(b"DSSEv1 ");
    out.extend_from_slice(type_len.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload_type.as_bytes());
    out.push(b' ');
    out.extend_from_slice(body_len.as_bytes());
    out.push(b' ');
    out.extend_from_slice(body);
    out
}

/// Signs an online Ed25519 public key certificate with a root key.
pub fn certify_key(
    root: &Ed25519KeyPair,
    serial: u64,
    online_public_key: &[u8; 32],
    not_after: i64,
    now: i64,
) -> Result<(Vec<u8>, [u8; 64]), IndexRejected> {
    if serial == 0 || not_after <= now || not_after > now.saturating_add(CERT_MAX_LIFETIME_SECS) {
        return Err(IndexRejected::Malformed);
    }
    let cert = KeyCert {
        serial,
        key: encode_lower_hex(online_public_key),
        not_after,
    };
    let cert_bytes = serde_json::to_vec(&cert).map_err(|_| IndexRejected::Malformed)?;
    if cert_bytes.len() > INDEX_CERT_BYTES {
        return Err(IndexRejected::Malformed);
    }
    let msg = pae(CERT_PAYLOAD_TYPE, &cert_bytes);
    let sig = root.sign(&msg);
    let sig_arr: [u8; 64] = sig
        .as_ref()
        .try_into()
        .map_err(|_| IndexRejected::Malformed)?;
    Ok((cert_bytes, sig_arr))
}

/// Signs raw index bytes with an online key and builds the length-prefixed envelope.
pub fn sign_index(
    cert_bytes: &[u8],
    cert_sig: &[u8; 64],
    online: &Ed25519KeyPair,
    index_bytes: &[u8],
) -> Result<Vec<u8>, IndexRejected> {
    if cert_bytes.is_empty()
        || cert_bytes.len() > INDEX_CERT_BYTES
        || index_bytes.is_empty()
        || index_bytes.len() > INDEX_BYTES
    {
        return Err(IndexRejected::Malformed);
    }
    let msg = pae(INDEX_PAYLOAD_TYPE, index_bytes);
    let idx_sig = online.sign(&msg);
    let idx_sig_arr: [u8; 64] = idx_sig
        .as_ref()
        .try_into()
        .map_err(|_| IndexRejected::Malformed)?;

    let mut out = Vec::with_capacity(320 + cert_bytes.len() + index_bytes.len());
    out.extend_from_slice(HEADER_MAGIC.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(format!("cert {}\n", cert_bytes.len()).as_bytes());
    out.extend_from_slice(cert_bytes);
    out.extend_from_slice(format!("cert-sig {}\n", encode_lower_hex(cert_sig)).as_bytes());
    out.extend_from_slice(format!("index-sig {}\n", encode_lower_hex(&idx_sig_arr)).as_bytes());
    out.extend_from_slice(format!("index {}\n", index_bytes.len()).as_bytes());
    out.extend_from_slice(index_bytes);
    Ok(out)
}

struct ParsedEnvelope<'a> {
    cert_bytes: &'a [u8],
    cert_sig: [u8; 64],
    index_sig: [u8; 64],
    index_bytes: &'a [u8],
}

/// Verifies a signed store index file against `roots` and `state` at Unix time `now`.
///
/// Both signatures are checked over raw bytes before any JSON parsing runs. On any rejection no
/// updated [`TrustState`] is returned.
pub fn verify<'a>(
    file: &'a [u8],
    roots: &[[u8; 32]],
    state: &TrustState,
    now: i64,
) -> Result<(Verified<'a>, TrustState), IndexRejected> {
    let env = parse_envelope(file)?;
    verify_cert_signature(env.cert_bytes, &env.cert_sig, roots)?;

    let cert = parse_cert(env.cert_bytes)?;
    if cert.serial == 0 {
        return Err(IndexRejected::Malformed);
    }
    if cert.serial < state.highest_cert_serial {
        return Err(IndexRejected::CertRolledBack);
    }
    if now >= cert.not_after {
        return Err(IndexRejected::CertExpired);
    }
    let online_pub = decode_lower_hex::<32>(&cert.key)?;

    let index_pae = pae(INDEX_PAYLOAD_TYPE, env.index_bytes);
    UnparsedPublicKey::new(&ED25519, &online_pub)
        .verify(&index_pae, &env.index_sig)
        .map_err(|_| IndexRejected::BadIndexSignature)?;

    let head = parse_index_head(env.index_bytes)?;
    if head.version == 0 {
        return Err(IndexRejected::Malformed);
    }
    let index_sha = sha256(env.index_bytes);
    if head.version < state.highest_index_version {
        return Err(IndexRejected::IndexRolledBack);
    }
    if head.version == state.highest_index_version
        && let Some(prev) = state.index_sha256
        && prev != index_sha
    {
        return Err(IndexRejected::ConflictingIndex);
    }
    if now >= head.expires {
        return Err(IndexRejected::IndexExpired);
    }
    if head.expires > now.saturating_add(INDEX_LIFETIME_SECS) || head.expires > cert.not_after {
        return Err(IndexRejected::IndexLifetimeTooLong);
    }

    let next_state = TrustState {
        highest_cert_serial: cert.serial,
        highest_index_version: head.version,
        index_sha256: Some(index_sha),
    };
    Ok((
        Verified {
            cert,
            head,
            index_bytes: env.index_bytes,
        },
        next_state,
    ))
}

fn parse_envelope(file: &[u8]) -> Result<ParsedEnvelope<'_>, IndexRejected> {
    let rest = consume_exact_line(file, HEADER_MAGIC.as_bytes())?;
    let (cert_len, rest) = consume_len_line(rest, b"cert ", INDEX_CERT_BYTES)?;
    if rest.len() < cert_len {
        return Err(IndexRejected::Malformed);
    }
    let (cert_bytes, rest) = rest.split_at(cert_len);
    let (cert_sig, rest) = consume_sig_line(rest, b"cert-sig ")?;
    let (index_sig, rest) = consume_sig_line(rest, b"index-sig ")?;
    let (index_len, rest) = consume_len_line(rest, b"index ", INDEX_BYTES)?;
    if rest.len() != index_len {
        return Err(IndexRejected::Malformed);
    }
    Ok(ParsedEnvelope {
        cert_bytes,
        cert_sig,
        index_sig,
        index_bytes: rest,
    })
}

fn consume_exact_line<'a>(input: &'a [u8], expected: &[u8]) -> Result<&'a [u8], IndexRejected> {
    let rest = input
        .strip_prefix(expected)
        .ok_or(IndexRejected::Malformed)?;
    rest.strip_prefix(b"\n").ok_or(IndexRejected::Malformed)
}

fn consume_len_line<'a>(
    input: &'a [u8],
    prefix: &[u8],
    cap: usize,
) -> Result<(usize, &'a [u8]), IndexRejected> {
    let rest = input.strip_prefix(prefix).ok_or(IndexRejected::Malformed)?;
    let lf = rest
        .iter()
        .position(|&b| b == b'\n')
        .ok_or(IndexRejected::Malformed)?;
    let digits = &rest[..lf];
    if digits.is_empty()
        || digits.len() > MAX_LENGTH_DIGITS
        || digits[0] == b'0'
        || !digits.iter().all(u8::is_ascii_digit)
    {
        return Err(IndexRejected::Malformed);
    }
    let text = std::str::from_utf8(digits).map_err(|_| IndexRejected::Malformed)?;
    let value: usize = text.parse().map_err(|_| IndexRejected::Malformed)?;
    if value == 0 || value > cap {
        return Err(IndexRejected::Malformed);
    }
    Ok((value, &rest[lf + 1..]))
}

fn consume_sig_line<'a>(
    input: &'a [u8],
    prefix: &[u8],
) -> Result<([u8; 64], &'a [u8]), IndexRejected> {
    let rest = input.strip_prefix(prefix).ok_or(IndexRejected::Malformed)?;
    if rest.len() < SIG_HEX_LEN + 1 || rest[SIG_HEX_LEN] != b'\n' {
        return Err(IndexRejected::Malformed);
    }
    let hex_str =
        std::str::from_utf8(&rest[..SIG_HEX_LEN]).map_err(|_| IndexRejected::Malformed)?;
    let sig = decode_lower_hex::<64>(hex_str)?;
    Ok((sig, &rest[SIG_HEX_LEN + 1..]))
}

fn verify_cert_signature(
    cert_bytes: &[u8],
    cert_sig: &[u8; 64],
    roots: &[[u8; 32]],
) -> Result<(), IndexRejected> {
    if roots.is_empty() {
        return Err(IndexRejected::BadCertSignature);
    }
    let cert_pae = pae(CERT_PAYLOAD_TYPE, cert_bytes);
    for root in roots {
        if UnparsedPublicKey::new(&ED25519, root)
            .verify(&cert_pae, cert_sig)
            .is_ok()
        {
            return Ok(());
        }
    }
    Err(IndexRejected::BadCertSignature)
}

fn parse_cert(bytes: &[u8]) -> Result<KeyCert, IndexRejected> {
    #[cfg(test)]
    PARSE_CALLS.fetch_add(1, Ordering::Relaxed);
    let cert: KeyCert = serde_json::from_slice(bytes).map_err(|_| IndexRejected::Malformed)?;
    if cert.key.len() != PUBKEY_HEX_LEN {
        return Err(IndexRejected::Malformed);
    }
    Ok(cert)
}

fn parse_index_head(bytes: &[u8]) -> Result<IndexHead, IndexRejected> {
    #[cfg(test)]
    PARSE_CALLS.fetch_add(1, Ordering::Relaxed);
    serde_json::from_slice(bytes).map_err(|_| IndexRejected::Malformed)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let d = digest::digest(&digest::SHA256, bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0F)] as char);
    }
    out
}

fn decode_lower_hex<const N: usize>(hex: &str) -> Result<[u8; N], IndexRejected> {
    let bytes = hex.as_bytes();
    if bytes.len() != N * 2 {
        return Err(IndexRejected::Malformed);
    }
    let mut out = [0u8; N];
    for (slot, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, IndexRejected> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        _ => Err(IndexRejected::Malformed),
    }
}

#[cfg(test)]
mod tests {
    use ring::rand::SystemRandom;
    use ring::signature::KeyPair;

    use super::*;

    const NOW: i64 = 1_750_000_000;

    fn gen_key() -> Ed25519KeyPair {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    fn pub_bytes(kp: &Ed25519KeyPair) -> [u8; 32] {
        kp.public_key().as_ref().try_into().unwrap()
    }

    fn build_valid(
        root: &Ed25519KeyPair,
        online: &Ed25519KeyPair,
        serial: u64,
        not_after: i64,
        version: u64,
        expires: i64,
    ) -> Vec<u8> {
        let (cert_bytes, cert_sig) =
            certify_key(root, serial, &pub_bytes(online), not_after, NOW).unwrap();
        let index_json = format!(r#"{{"version":{version},"expires":{expires},"plugins":[]}}"#);
        sign_index(&cert_bytes, &cert_sig, online, index_json.as_bytes()).unwrap()
    }

    #[test]
    fn sign_and_verify_round_trip_and_borrows_input_slice() {
        let root = gen_key();
        let online = gen_key();
        let file = build_valid(&root, &online, 1, NOW + 86_400 * 30, 1, NOW + 86_400);
        let state = TrustState::default();
        let (verified, next) = verify(&file, &[pub_bytes(&root)], &state, NOW).unwrap();
        assert_eq!(verified.cert.serial, 1);
        assert_eq!(verified.head.version, 1);
        assert_eq!(next.highest_cert_serial, 1);
        assert_eq!(next.highest_index_version, 1);
        assert!(next.index_sha256.is_some());

        // Returned slice must point inside the exact input buffer.
        let file_start = file.as_ptr() as usize;
        let file_end = file_start + file.len();
        let slice_start = verified.index_bytes.as_ptr() as usize;
        let slice_end = slice_start + verified.index_bytes.len();
        assert!(slice_start >= file_start && slice_end <= file_end);
    }

    #[test]
    fn torn_file_at_every_byte_offset_is_rejected() {
        let root = gen_key();
        let online = gen_key();
        let file = build_valid(&root, &online, 1, NOW + 86_400 * 10, 1, NOW + 86_400);
        let state = TrustState::default();
        for cut in 0..file.len() {
            assert!(
                verify(&file[..cut], &[pub_bytes(&root)], &state, NOW).is_err(),
                "cut at {cut} unexpectedly verified"
            );
        }
    }

    #[test]
    fn trailing_byte_leading_zero_nine_digits_uppercase_and_sig_len_rejected() {
        let root = gen_key();
        let online = gen_key();
        let file = build_valid(&root, &online, 1, NOW + 86_400 * 10, 1, NOW + 86_400);
        let state = TrustState::default();

        let mut trailing = file.clone();
        trailing.push(b'\n');
        assert_eq!(
            verify(&trailing, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        let text = String::from_utf8(file.clone()).unwrap();
        let leading_zero = text.replacen("cert ", "cert 0", 1);
        assert_eq!(
            verify(leading_zero.as_bytes(), &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        let nine_digits = b"flash-index 1\ncert 123456789\n";
        assert_eq!(
            verify(nine_digits, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        let pos = text.find("cert-sig ").unwrap() + "cert-sig ".len();
        let mut upper = text.clone();
        upper.replace_range(pos..pos + 128, &text[pos..pos + 128].to_ascii_uppercase());
        assert_eq!(
            verify(upper.as_bytes(), &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        // Shorten cert-sig by 1 hex digit.
        let pos = text.find("cert-sig ").unwrap() + "cert-sig ".len();
        let mut short_sig = text.clone();
        short_sig.remove(pos);
        assert_eq!(
            verify(short_sig.as_bytes(), &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        // Lengthen index-sig by 1 hex digit.
        let pos = text.find("index-sig ").unwrap() + "index-sig ".len();
        let mut long_sig = text;
        long_sig.insert(pos, '0');
        assert_eq!(
            verify(long_sig.as_bytes(), &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );
    }

    #[test]
    fn flipped_bits_and_wrong_root_fail_without_parsing() {
        let root = gen_key();
        let other_root = gen_key();
        let online = gen_key();
        let file = build_valid(&root, &online, 1, NOW + 86_400 * 10, 1, NOW + 86_400);
        let state = TrustState::default();

        PARSE_CALLS.store(0, Ordering::Relaxed);
        assert_eq!(
            verify(&file, &[pub_bytes(&other_root)], &state, NOW),
            Err(IndexRejected::BadCertSignature)
        );
        assert_eq!(PARSE_CALLS.load(Ordering::Relaxed), 0);

        // Flip a bit in the certificate body.
        let cert_pos = file
            .windows(b"{\"serial\"".len())
            .position(|w| w == b"{\"serial\"")
            .unwrap();
        let mut bad_cert = file.clone();
        bad_cert[cert_pos + 2] ^= 1;
        PARSE_CALLS.store(0, Ordering::Relaxed);
        assert_eq!(
            verify(&bad_cert, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::BadCertSignature)
        );
        assert_eq!(PARSE_CALLS.load(Ordering::Relaxed), 0);

        // Flip a bit in the index body: cert parses (1 call), index does not.
        let idx_pos = file.len() - 3;
        let mut bad_idx = file.clone();
        bad_idx[idx_pos] ^= 1;
        PARSE_CALLS.store(0, Ordering::Relaxed);
        assert_eq!(
            verify(&bad_idx, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::BadIndexSignature)
        );
        assert_eq!(PARSE_CALLS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn rollback_conflict_expiry_and_lifetime_rules() {
        let root = gen_key();
        let online = gen_key();
        let state = TrustState {
            highest_cert_serial: 5,
            highest_index_version: 10,
            index_sha256: Some([0xAB; 32]),
        };

        // Cert rolled back.
        let f = build_valid(&root, &online, 4, NOW + 86_400 * 10, 11, NOW + 86_400);
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::CertRolledBack)
        );

        // Cert expired (now == notAfter).
        let f = build_valid(&root, &online, 5, NOW + 100, 11, NOW + 50);
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW + 100),
            Err(IndexRejected::CertExpired)
        );

        // Index rolled back.
        let f = build_valid(&root, &online, 5, NOW + 86_400 * 10, 9, NOW + 86_400);
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::IndexRolledBack)
        );

        // Same version with different bytes -> ConflictingIndex.
        let f = build_valid(&root, &online, 5, NOW + 86_400 * 10, 10, NOW + 86_400);
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::ConflictingIndex)
        );

        // Index expired (now == expires).
        let f = build_valid(&root, &online, 5, NOW + 86_400 * 10, 11, NOW);
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::IndexExpired)
        );

        // Index expires > now + 7 days.
        let f = build_valid(
            &root,
            &online,
            5,
            NOW + 86_400 * 30,
            11,
            NOW + INDEX_LIFETIME_SECS + 1,
        );
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::IndexLifetimeTooLong)
        );

        // Index expires > cert.notAfter.
        let f = build_valid(&root, &online, 5, NOW + 3600, 11, NOW + 7200);
        assert_eq!(
            verify(&f, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::IndexLifetimeTooLong)
        );
    }

    #[test]
    fn rejects_unknown_or_repeated_cert_fields_and_missing_index_version() {
        let root = gen_key();
        let online = gen_key();
        let pub_hex = encode_lower_hex(&pub_bytes(&online));
        let state = TrustState::default();

        // Unknown cert field, validly signed by root.
        let bad_cert_json = format!(
            r#"{{"serial":1,"key":"{pub_hex}","notAfter":{},"extra":1}}"#,
            NOW + 86_400
        );
        let sig = root.sign(&pae(CERT_PAYLOAD_TYPE, bad_cert_json.as_bytes()));
        let sig_arr: [u8; 64] = sig.as_ref().try_into().unwrap();
        let idx = format!(r#"{{"version":1,"expires":{}}}"#, NOW + 3600);
        let file = sign_index(bad_cert_json.as_bytes(), &sig_arr, &online, idx.as_bytes()).unwrap();
        assert_eq!(
            verify(&file, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        // Repeated cert field.
        let dup_cert = format!(
            r#"{{"serial":1,"serial":2,"key":"{pub_hex}","notAfter":{}}}"#,
            NOW + 86_400
        );
        let sig = root.sign(&pae(CERT_PAYLOAD_TYPE, dup_cert.as_bytes()));
        let sig_arr: [u8; 64] = sig.as_ref().try_into().unwrap();
        let file = sign_index(dup_cert.as_bytes(), &sig_arr, &online, idx.as_bytes()).unwrap();
        assert_eq!(
            verify(&file, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );

        // Missing index version.
        let (cert_bytes, cert_sig) =
            certify_key(&root, 1, &pub_bytes(&online), NOW + 86_400, NOW).unwrap();
        let bad_idx = format!(r#"{{"expires":{}}}"#, NOW + 3600);
        let file = sign_index(&cert_bytes, &cert_sig, &online, bad_idx.as_bytes()).unwrap();
        assert_eq!(
            verify(&file, &[pub_bytes(&root)], &state, NOW),
            Err(IndexRejected::Malformed)
        );
    }

    #[test]
    fn non_canonical_signature_s_plus_l_is_rejected() {
        // Ed25519 group order L in little-endian:
        // 2^252 + 27742317777372353535851937790883648493
        const L: [u8; 32] = [
            0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9,
            0xde, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x10,
        ];
        let root = gen_key();
        let online = gen_key();
        let (cert_bytes, mut cert_sig) =
            certify_key(&root, 1, &pub_bytes(&online), NOW + 86_400 * 10, NOW).unwrap();

        // Add L to S (bytes 32..64 of cert_sig) without reducing mod L.
        let mut carry: u16 = 0;
        for i in 0..32 {
            let sum = u16::from(cert_sig[32 + i]) + u16::from(L[i]) + carry;
            cert_sig[32 + i] = (sum & 0xFF) as u8;
            carry = sum >> 8;
        }
        let idx = format!(r#"{{"version":1,"expires":{}}}"#, NOW + 3600);
        let file = sign_index(&cert_bytes, &cert_sig, &online, idx.as_bytes()).unwrap();
        assert_eq!(
            verify(&file, &[pub_bytes(&root)], &TrustState::default(), NOW),
            Err(IndexRejected::BadCertSignature)
        );
    }
}
