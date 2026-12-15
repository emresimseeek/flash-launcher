//! Wire envelopes, DSSE pre-authentication encoding, and signing body schemas for store verdicts
//! and signed indexes.
//!
//! Envelopes carry length-prefixed raw payload bytes so callers verify Ed25519 signatures over
//! exact wire bytes before parsing any JSON, avoiding JSON canonicalization pitfalls.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::store::index::BlobRef;
use crate::store::report::Finding;

/// DSSE payload type for approval worker verdicts.
pub const VERDICT_PAYLOAD_TYPE: &str = "application/vnd.flash.verdict+json";
/// DSSE payload type for the signed store index body.
pub const INDEX_PAYLOAD_TYPE: &str = "application/vnd.flash.index+json";
/// DSSE payload type for online signing key certificates.
pub const KEY_CERT_PAYLOAD_TYPE: &str = "application/vnd.flash.key-cert+json";
/// Media type served by `GET /store/index`.
pub const SIGNED_INDEX_CONTENT_TYPE: &str = "application/vnd.flash.signed-index";

/// Maximum byte length of a key certificate JSON body inside a signed index (1 KiB).
pub const INDEX_CERT_BYTES: usize = 1024;
/// Maximum byte length of the index JSON body inside a signed index (8 MiB).
pub const INDEX_BYTES: usize = 8 * 1024 * 1024;
/// Maximum lifetime a client accepts for a signed index (7 days in seconds).
pub const INDEX_LIFETIME_S: i64 = 7 * 24 * 60 * 60;
/// Maximum byte length of a verdict JSON body (512 KiB).
pub const VERDICT_BODY_BYTES: usize = 512 * 1024;
/// Byte length of an Ed25519 public key.
pub const ED25519_PUBLIC_KEY_BYTES: usize = 32;
/// Byte length of an Ed25519 signature.
pub const ED25519_SIGNATURE_BYTES: usize = 64;

/// Production Ed25519 root public key as 64 lowercase hex characters, once generated and stored
/// in the owner's vault. A development key is never compiled in; tests and dev runs pass their
/// own root explicitly.
pub const STORE_ROOT_KEY: Option<&str> = None;

const MAX_ENVELOPE_LENGTH_DIGITS: usize = 8;
const VERDICT_HEADER: &[u8] = b"flash-verdict 1\n";
const INDEX_HEADER: &[u8] = b"flash-index 1\n";
const SIG_PREFIX: &[u8] = b"sig ";
const BODY_PREFIX: &[u8] = b"body ";
const CERT_PREFIX: &[u8] = b"cert ";
const CERT_SIG_PREFIX: &[u8] = b"cert-sig ";
const INDEX_SIG_PREFIX: &[u8] = b"index-sig ";
const INDEX_PREFIX: &[u8] = b"index ";

/// Computes the `DSSEv1` pre-authentication encoding:
/// `"DSSEv1" SP LEN(payload_type) SP payload_type SP LEN(body) SP body`.
///
/// Binding the payload type into the signed bytes prevents a verdict, key certificate or index
/// from ever verifying under another role's type string.
#[must_use]
pub fn dsse_pae(payload_type: &str, body: &[u8]) -> Vec<u8> {
    let type_bytes = payload_type.as_bytes();
    let mut out = Vec::with_capacity(32 + type_bytes.len() + body.len());
    out.extend_from_slice(b"DSSEv1 ");
    push_decimal(&mut out, type_bytes.len());
    out.push(b' ');
    out.extend_from_slice(type_bytes);
    out.push(b' ');
    push_decimal(&mut out, body.len());
    out.push(b' ');
    out.extend_from_slice(body);
    out
}

/// Encodes `bytes` as lowercase ASCII hexadecimal.
#[must_use]
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

/// Decodes an exact-length lowercase ASCII hexadecimal string into `[u8; N]`.
///
/// Uppercase hex is rejected so keys, digests and signatures have one canonical wire spelling.
#[must_use]
pub fn decode_hex_fixed<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let bytes = hex.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (slot, pair) in out.iter_mut().zip(pairs) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// Why an envelope failed framing validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvelopeRejected {
    Malformed(&'static str),
}

impl fmt::Display for EnvelopeRejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(reason) => write!(f, "malformed envelope: {reason}"),
        }
    }
}

impl std::error::Error for EnvelopeRejected {}

/// Decoded framing of a `flash-verdict 1` envelope, borrowing `body` from the input buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerdictEnvelope<'a> {
    pub sig: [u8; ED25519_SIGNATURE_BYTES],
    pub body: &'a [u8],
}

/// Encodes a `flash-verdict 1` envelope from a 64-byte Ed25519 signature and raw JSON body bytes.
pub fn encode_verdict_envelope(
    sig: &[u8; ED25519_SIGNATURE_BYTES],
    body: &[u8],
) -> Result<Vec<u8>, EnvelopeRejected> {
    if body.is_empty() || body.len() > VERDICT_BODY_BYTES {
        return Err(EnvelopeRejected::Malformed(
            "verdict body length out of bounds",
        ));
    }
    let sig_hex = encode_hex_lower(sig);
    let mut out = Vec::with_capacity(VERDICT_HEADER.len() + 160 + body.len());
    out.extend_from_slice(VERDICT_HEADER);
    out.extend_from_slice(SIG_PREFIX);
    out.extend_from_slice(sig_hex.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(BODY_PREFIX);
    push_decimal(&mut out, body.len());
    out.push(b'\n');
    out.extend_from_slice(body);
    Ok(out)
}

/// Validates framing and extracts the signature and raw body slice of a `flash-verdict 1` file.
///
/// Callers must verify `sig` over `dsse_pae(VERDICT_PAYLOAD_TYPE, envelope.body)` before parsing
/// `envelope.body` as [`VerdictBody`].
pub fn decode_verdict_envelope(file: &[u8]) -> Result<VerdictEnvelope<'_>, EnvelopeRejected> {
    let rest = file
        .strip_prefix(VERDICT_HEADER)
        .ok_or(EnvelopeRejected::Malformed(
            "missing or unsupported verdict header",
        ))?;
    let (sig_line, rest) = take_line(rest)?;
    let sig = parse_sig_line(sig_line, SIG_PREFIX)?;
    let (body_line, rest) = take_line(rest)?;
    let body_len = parse_len_line(body_line, BODY_PREFIX, VERDICT_BODY_BYTES)?;
    if rest.len() != body_len {
        return Err(EnvelopeRejected::Malformed(
            "verdict body length mismatch or trailing bytes",
        ));
    }
    Ok(VerdictEnvelope { sig, body: rest })
}

/// Decoded framing of a `flash-index 1` envelope, borrowing `cert` and `index` from the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexEnvelope<'a> {
    pub cert: &'a [u8],
    pub cert_sig: [u8; ED25519_SIGNATURE_BYTES],
    pub index_sig: [u8; ED25519_SIGNATURE_BYTES],
    pub index: &'a [u8],
}

/// Encodes a `flash-index 1` envelope from raw certificate bytes, signatures, and raw index bytes.
pub fn encode_index_envelope(
    cert: &[u8],
    cert_sig: &[u8; ED25519_SIGNATURE_BYTES],
    index_sig: &[u8; ED25519_SIGNATURE_BYTES],
    index: &[u8],
) -> Result<Vec<u8>, EnvelopeRejected> {
    if cert.is_empty() || cert.len() > INDEX_CERT_BYTES {
        return Err(EnvelopeRejected::Malformed(
            "certificate length out of bounds",
        ));
    }
    if index.is_empty() || index.len() > INDEX_BYTES {
        return Err(EnvelopeRejected::Malformed("index length out of bounds"));
    }
    let cert_sig_hex = encode_hex_lower(cert_sig);
    let index_sig_hex = encode_hex_lower(index_sig);
    let mut out = Vec::with_capacity(INDEX_HEADER.len() + 320 + cert.len() + index.len());
    out.extend_from_slice(INDEX_HEADER);
    out.extend_from_slice(CERT_PREFIX);
    push_decimal(&mut out, cert.len());
    out.push(b'\n');
    out.extend_from_slice(cert);
    out.extend_from_slice(CERT_SIG_PREFIX);
    out.extend_from_slice(cert_sig_hex.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(INDEX_SIG_PREFIX);
    out.extend_from_slice(index_sig_hex.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(INDEX_PREFIX);
    push_decimal(&mut out, index.len());
    out.push(b'\n');
    out.extend_from_slice(index);
    Ok(out)
}

/// Validates framing and extracts the raw certificate, signatures and index bytes of a
/// `flash-index 1` file.
///
/// Callers must verify `cert_sig` over `dsse_pae(KEY_CERT_PAYLOAD_TYPE, envelope.cert)` before
/// parsing [`KeyCert`], and verify `index_sig` over `dsse_pae(INDEX_PAYLOAD_TYPE, envelope.index)`
/// before parsing [`IndexHead`] or [`crate::store::IndexBody`].
pub fn decode_index_envelope(file: &[u8]) -> Result<IndexEnvelope<'_>, EnvelopeRejected> {
    let rest = file
        .strip_prefix(INDEX_HEADER)
        .ok_or(EnvelopeRejected::Malformed(
            "missing or unsupported index header",
        ))?;
    let (cert_len_line, rest) = take_line(rest)?;
    let cert_len = parse_len_line(cert_len_line, CERT_PREFIX, INDEX_CERT_BYTES)?;
    if rest.len() < cert_len {
        return Err(EnvelopeRejected::Malformed("truncated certificate bytes"));
    }
    let (cert, rest) = rest.split_at(cert_len);
    let (cert_sig_line, rest) = take_line(rest)?;
    let cert_sig = parse_sig_line(cert_sig_line, CERT_SIG_PREFIX)?;
    let (index_sig_line, rest) = take_line(rest)?;
    let index_sig = parse_sig_line(index_sig_line, INDEX_SIG_PREFIX)?;
    let (index_len_line, rest) = take_line(rest)?;
    let index_len = parse_len_line(index_len_line, INDEX_PREFIX, INDEX_BYTES)?;
    if rest.len() != index_len {
        return Err(EnvelopeRejected::Malformed(
            "index length mismatch or trailing bytes",
        ));
    }
    Ok(IndexEnvelope {
        cert,
        cert_sig,
        index_sig,
        index: rest,
    })
}

/// Online signing key certificate signed by the root key.
///
/// Unknown members are refused so a certificate carries only its exact verified fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[non_exhaustive]
pub struct KeyCert {
    pub serial: u64,
    pub key: String,
    pub not_after: i64,
}

impl KeyCert {
    #[must_use]
    pub fn new(serial: u64, key: String, not_after: i64) -> Self {
        Self {
            serial,
            key,
            not_after,
        }
    }
}

/// Minimal header fields parsed from a verified index body for rollback and expiry checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct IndexHead {
    pub version: u64,
    pub expires: i64,
}

impl IndexHead {
    #[must_use]
    pub const fn new(version: u64, expires: i64) -> Self {
        Self { version, expires }
    }
}

/// Monotonic client trust state persisted alongside a verified cached index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct TrustState {
    pub highest_cert_serial: u64,
    pub highest_index_version: u64,
    pub index_sha256: String,
}

impl TrustState {
    #[must_use]
    pub fn new(highest_cert_serial: u64, highest_index_version: u64, index_sha256: String) -> Self {
        Self {
            highest_cert_serial,
            highest_index_version,
            index_sha256,
        }
    }
}

/// Outcome of an approval worker job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum VerdictOutcome {
    Approved,
    Rejected,
    /// An outcome newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl VerdictOutcome {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }
}

/// Exact toolchain versions and image digest recorded inside an approval verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct ToolchainInfo {
    pub flash: String,
    pub cli: String,
    pub node: String,
    pub typescript: String,
    pub jco: String,
    pub image: String,
}

/// Fields used to construct a [`ToolchainInfo`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainInfoParts {
    pub flash: String,
    pub cli: String,
    pub node: String,
    pub typescript: String,
    pub jco: String,
    pub image: String,
}

impl ToolchainInfo {
    #[must_use]
    pub fn new(parts: ToolchainInfoParts) -> Self {
        let ToolchainInfoParts {
            flash,
            cli,
            node,
            typescript,
            jco,
            image,
        } = parts;
        Self {
            flash,
            cli,
            node,
            typescript,
            jco,
            image,
        }
    }
}

/// Signed verdict payload produced by the approval worker and re-verified by the API and signer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct VerdictBody {
    pub submission: i64,
    pub plugin: String,
    pub version: String,
    pub build: u32,
    pub outcome: VerdictOutcome,
    #[serde(default)]
    pub findings: Vec<Finding>,
    pub source: BlobRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<BlobRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<BlobRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<BlobRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<BlobRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contacted_hosts: Vec<String>,
    pub toolchain: ToolchainInfo,
    pub created_at: i64,
}

/// Fields used to construct a [`VerdictBody`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictBodyParts {
    pub submission: i64,
    pub plugin: String,
    pub version: String,
    pub build: u32,
    pub outcome: VerdictOutcome,
    pub findings: Vec<Finding>,
    pub source: BlobRef,
    pub package: Option<BlobRef>,
    pub listing: Option<BlobRef>,
    pub media: Vec<BlobRef>,
    pub manifest_sha256: Option<String>,
    pub contacted_hosts: Vec<String>,
    pub toolchain: ToolchainInfo,
    pub created_at: i64,
}

impl VerdictBody {
    #[must_use]
    pub fn new(parts: VerdictBodyParts) -> Self {
        let VerdictBodyParts {
            submission,
            plugin,
            version,
            build,
            outcome,
            findings,
            source,
            package,
            listing,
            media,
            manifest_sha256,
            contacted_hosts,
            toolchain,
            created_at,
        } = parts;
        Self {
            submission,
            plugin,
            version,
            build,
            outcome,
            findings,
            source,
            package,
            listing,
            icon: None,
            media,
            manifest_sha256,
            contacted_hosts,
            toolchain,
            created_at,
        }
    }

    #[must_use]
    pub fn with_icon(mut self, icon: Option<BlobRef>) -> Self {
        self.icon = icon;
        self
    }
}

fn take_line(bytes: &[u8]) -> Result<(&[u8], &[u8]), EnvelopeRejected> {
    let lf = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or(EnvelopeRejected::Malformed("unterminated header line"))?;
    Ok((&bytes[..lf], &bytes[lf + 1..]))
}

fn parse_sig_line(
    line: &[u8],
    prefix: &[u8],
) -> Result<[u8; ED25519_SIGNATURE_BYTES], EnvelopeRejected> {
    let hex_bytes = line
        .strip_prefix(prefix)
        .ok_or(EnvelopeRejected::Malformed("missing signature header"))?;
    let hex_str = std::str::from_utf8(hex_bytes)
        .map_err(|_| EnvelopeRejected::Malformed("signature is not UTF-8"))?;
    decode_hex_fixed::<ED25519_SIGNATURE_BYTES>(hex_str).ok_or(EnvelopeRejected::Malformed(
        "signature is not 128 lowercase hex",
    ))
}

fn parse_len_line(line: &[u8], prefix: &[u8], cap: usize) -> Result<usize, EnvelopeRejected> {
    let digits = line
        .strip_prefix(prefix)
        .ok_or(EnvelopeRejected::Malformed("missing length header"))?;
    if digits.is_empty() || digits.len() > MAX_ENVELOPE_LENGTH_DIGITS || digits[0] == b'0' {
        return Err(EnvelopeRejected::Malformed("invalid length field"));
    }
    let mut len: usize = 0;
    for &b in digits {
        if !b.is_ascii_digit() {
            return Err(EnvelopeRejected::Malformed("non-digit in length field"));
        }
        len = len
            .checked_mul(10)
            .and_then(|v| v.checked_add(usize::from(b - b'0')))
            .ok_or(EnvelopeRejected::Malformed("length overflow"))?;
    }
    if len == 0 || len > cap {
        return Err(EnvelopeRejected::Malformed("length exceeds cap"));
    }
    Ok(len)
}

fn push_decimal(out: &mut Vec<u8>, value: usize) {
    use std::io::Write;
    // Writing into a Vec<u8> is infallible.
    let _ = write!(out, "{value}");
}
