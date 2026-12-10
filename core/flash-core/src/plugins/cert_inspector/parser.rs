//! Pure-Rust ASN.1 DER / PEM X.509 v1/v3 certificate parser with private-key redaction shield.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use ring::digest::{SHA256, digest};

/// Maximum certificate file size read into memory (1 MiB).
const MAX_CERT_FILE_BYTES: u64 = 1024 * 1024;

/// Seconds in one day.
const SECS_PER_DAY: i64 = 86_400;

/// Explicit redaction notice shown whenever a private key block is detected in input.
pub const PRIVATE_KEY_WARNING: &str = "[Private Key Redacted - Do Not Share]";

/// Validity status computed relative to a UTC timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertValidityStatus {
    /// Certificate `notAfter` has already passed.
    Expired,
    /// Certificate expires in fewer than 30 days.
    ExpiringSoon(i64),
    /// Certificate is valid with at least 30 days remaining.
    Valid(i64),
}

impl CertValidityStatus {
    /// Short human-readable badge.
    #[must_use]
    pub fn badge(self) -> String {
        match self {
            Self::Expired => "EXPIRED".to_owned(),
            Self::ExpiringSoon(days) => format!("Expiring Soon ({days}d)"),
            Self::Valid(days) => format!("Valid ({days}d left)"),
        }
    }
}

/// Parsed X.509 certificate metadata (never contains private key bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCertificate {
    /// Backing file path if loaded from disk.
    pub source_path: Option<PathBuf>,
    /// Subject Common Name (CN) / Organization (O).
    pub subject: String,
    /// Issuer Common Name (CN) / Organization (O).
    pub issuer: String,
    /// Serial number formatted as uppercase colon-separated hex.
    pub serial_hex: String,
    /// `notBefore` formatted as `YYYY-MM-DD HH:MM:SS UTC`.
    pub not_before_text: String,
    /// `notAfter` formatted as `YYYY-MM-DD HH:MM:SS UTC`.
    pub not_after_text: String,
    /// `notAfter` Unix epoch seconds.
    pub not_after_epoch: i64,
    /// Subject Alternative Name (`2.5.29.17`) DNS entries.
    pub san_dns: Vec<String>,
    /// Uppercase colon-separated SHA-256 fingerprint of DER bytes.
    pub sha256_fingerprint: String,
    /// True if the input also contained a private key block (which was redacted).
    pub private_key_redacted: bool,
}

impl ParsedCertificate {
    /// Evaluates expiry status against `now_epoch_secs`.
    #[must_use]
    pub fn validity_status(&self, now_epoch_secs: i64) -> CertValidityStatus {
        let diff = self.not_after_epoch - now_epoch_secs;
        if diff < 0 {
            CertValidityStatus::Expired
        } else {
            let days = diff / SECS_PER_DAY;
            if days < 30 {
                CertValidityStatus::ExpiringSoon(days)
            } else {
                CertValidityStatus::Valid(days)
            }
        }
    }
}

/// Returns true if `text` contains any PEM private key header.
#[must_use]
pub fn contains_private_key(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    upper.contains("BEGIN PRIVATE KEY")
        || upper.contains("BEGIN RSA PRIVATE KEY")
        || upper.contains("BEGIN EC PRIVATE KEY")
        || upper.contains("BEGIN OPENSSH PRIVATE KEY")
        || upper.contains("BEGIN ENCRYPTED PRIVATE KEY")
        || upper.contains("BEGIN DSA PRIVATE KEY")
}

/// Inspects a certificate file on disk (`.pem`, `.crt`, `.cer`, `.der`).
pub fn inspect_cert_file(path: &Path) -> Result<ParsedCertificate, String> {
    let meta = fs::metadata(path).map_err(|e| format!("cannot read certificate: {e}"))?;
    if !meta.is_file() {
        return Err("path is not a regular file".to_owned());
    }
    if meta.len() > MAX_CERT_FILE_BYTES {
        return Err("certificate file exceeds 1 MiB limit".to_owned());
    }
    let bytes = fs::read(path).map_err(|e| format!("cannot read certificate: {e}"))?;
    let mut parsed = inspect_cert_bytes(&bytes)?;
    parsed.source_path = Some(path.to_path_buf());
    Ok(parsed)
}

/// Inspects raw PEM text or DER bytes.
pub fn inspect_cert_bytes(raw: &[u8]) -> Result<ParsedCertificate, String> {
    if let Ok(text) = std::str::from_utf8(raw) {
        let has_priv = contains_private_key(text);
        if let Some(der) = extract_first_pem_cert(text) {
            let mut cert = parse_x509_der(&der)?;
            cert.private_key_redacted = has_priv;
            return Ok(cert);
        }
        if has_priv {
            return Err(PRIVATE_KEY_WARNING.to_owned());
        }
    }
    parse_x509_der(raw)
}

/// Parses an ASN.1 DER-encoded X.509 v1/v3 certificate.
pub fn parse_x509_der(der: &[u8]) -> Result<ParsedCertificate, String> {
    let (cert_body, _) = read_tlv(der, 0x30)?;
    let (tbs_body, _) = read_tlv(cert_body, 0x30)?;
    let mut cursor = tbs_body;

    // Optional explicit [0] version tag (`0xA0`).
    if cursor.first().copied() == Some(0xA0) {
        let (_, rest) = read_tlv(cursor, 0xA0)?;
        cursor = rest;
    }

    // SerialNumber (INTEGER `0x02`)
    let (serial_bytes, rest) = read_tlv(cursor, 0x02)?;
    let serial_hex = format_colon_hex(serial_bytes);
    cursor = rest;

    // Signature AlgorithmIdentifier (SEQUENCE `0x30`)
    let (_, rest) = read_tlv(cursor, 0x30)?;
    cursor = rest;

    // Issuer Name (SEQUENCE `0x30`)
    let (issuer_body, rest) = read_tlv(cursor, 0x30)?;
    let issuer = parse_x509_name(issuer_body);
    cursor = rest;

    // Validity (SEQUENCE `0x30`)
    let (validity_body, rest) = read_tlv(cursor, 0x30)?;
    let ((not_before_text, _), val_rest) = parse_x509_time(validity_body)?;
    let ((not_after_text, not_after_epoch), _) = parse_x509_time(val_rest)?;
    cursor = rest;

    // Subject Name (SEQUENCE `0x30`)
    let (subject_body, rest) = read_tlv(cursor, 0x30)?;
    let subject = parse_x509_name(subject_body);
    cursor = rest;

    // SubjectPublicKeyInfo (SEQUENCE `0x30`)
    let (_, rest) = read_tlv(cursor, 0x30)?;
    cursor = rest;

    // Scan remaining optional fields for v3 extensions `[3]` (`0xA3`).
    let mut san_dns = Vec::new();
    while !cursor.is_empty() {
        let (tag, value, next) = read_any_tlv(cursor)?;
        if tag == 0xA3 {
            extract_san_dns_from_extensions(value, &mut san_dns);
        }
        cursor = next;
    }

    let hash = digest(&SHA256, der);
    let sha256_fingerprint = format_colon_hex(hash.as_ref());

    Ok(ParsedCertificate {
        source_path: None,
        subject,
        issuer,
        serial_hex,
        not_before_text,
        not_after_text,
        not_after_epoch,
        san_dns,
        sha256_fingerprint,
        private_key_redacted: false,
    })
}

/// Formats a plain-text certificate summary (strictly excluding any private key material).
#[must_use]
pub fn format_cert_summary(cert: &ParsedCertificate, now_epoch_secs: i64) -> String {
    let mut out = String::new();
    if cert.private_key_redacted {
        let _ = writeln!(out, "{PRIVATE_KEY_WARNING}");
    }
    let _ = writeln!(out, "Subject: {}", cert.subject);
    let _ = writeln!(out, "Issuer: {}", cert.issuer);
    let _ = writeln!(
        out,
        "Validity: {} -> {} ({})",
        cert.not_before_text,
        cert.not_after_text,
        cert.validity_status(now_epoch_secs).badge(),
    );
    let _ = writeln!(out, "Serial: {}", cert.serial_hex);
    if !cert.san_dns.is_empty() {
        let _ = writeln!(out, "SAN DNS: {}", cert.san_dns.join(", "));
    }
    let _ = writeln!(out, "SHA-256: {}", cert.sha256_fingerprint);
    if let Some(path) = &cert.source_path {
        let _ = writeln!(out, "File: {}", path.display());
    }
    out
}

fn extract_first_pem_cert(text: &str) -> Option<Vec<u8>> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let start = text.find(BEGIN)? + BEGIN.len();
    let rest = &text[start..];
    let end = rest.find(END)?;
    decode_base64(&rest[..end])
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' => vals.push(b - b'A'),
            b'a'..=b'z' => vals.push(b - b'a' + 26),
            b'0'..=b'9' => vals.push(b - b'0' + 52),
            b'+' => vals.push(62),
            b'/' => vals.push(63),
            b'=' => vals.push(64),
            b' ' | b'\r' | b'\n' | b'\t' => {}
            _ => return None,
        }
    }
    if vals.len() % 4 != 0 || vals.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity((vals.len() / 4) * 3);
    for &[a, b, c, d] in vals.as_chunks::<4>().0 {
        if a == 64 || b == 64 {
            return None;
        }
        out.push((a << 2) | (b >> 4));
        if c != 64 {
            out.push((b << 4) | (c >> 2));
            if d != 64 {
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

fn read_tlv(data: &[u8], expected_tag: u8) -> Result<(&[u8], &[u8]), String> {
    let (tag, value, rest) = read_any_tlv(data)?;
    if tag != expected_tag {
        return Err(format!(
            "unexpected ASN.1 tag 0x{tag:02X} (expected 0x{expected_tag:02X})"
        ));
    }
    Ok((value, rest))
}

fn read_any_tlv(data: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    let &tag = data
        .first()
        .ok_or_else(|| "truncated ASN.1 tag".to_owned())?;
    let &len_byte = data
        .get(1)
        .ok_or_else(|| "truncated ASN.1 length".to_owned())?;
    let (len, header_len) = if (len_byte & 0x80) == 0 {
        (usize::from(len_byte), 2usize)
    } else {
        let count = usize::from(len_byte & 0x7F);
        if count == 0 || count > 4 || data.len() < 2 + count {
            return Err("invalid ASN.1 length encoding".to_owned());
        }
        let mut len = 0usize;
        for &b in &data[2..2 + count] {
            len = (len << 8) | usize::from(b);
        }
        (len, 2 + count)
    };
    let end = header_len
        .checked_add(len)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| "truncated ASN.1 value".to_owned())?;
    Ok((tag, &data[header_len..end], &data[end..]))
}

fn parse_x509_name(mut seq_body: &[u8]) -> String {
    let mut cn: Option<String> = None;
    let mut org: Option<String> = None;

    while let Ok((set_body, next_set)) = read_tlv(seq_body, 0x31) {
        let mut set_cursor = set_body;
        while let Ok((atv_body, next_atv)) = read_tlv(set_cursor, 0x30) {
            if let Ok((oid, val_rest)) = read_tlv(atv_body, 0x06)
                && let Ok((_, val_bytes, _)) = read_any_tlv(val_rest)
            {
                let text = String::from_utf8_lossy(val_bytes).into_owned();
                if oid == [0x55, 0x04, 0x03] && cn.is_none() {
                    cn = Some(text);
                } else if oid == [0x55, 0x04, 0x0A] && org.is_none() {
                    org = Some(text);
                }
            }
            set_cursor = next_atv;
        }
        seq_body = next_set;
    }

    match (cn, org) {
        (Some(c), Some(o)) if c != o => format!("{c} ({o})"),
        (Some(c), _) => c,
        (None, Some(o)) => o,
        (None, None) => "(unknown)".to_owned(),
    }
}

fn parse_x509_time(data: &[u8]) -> Result<((String, i64), &[u8]), String> {
    let (tag, bytes, rest) = read_any_tlv(data)?;
    let s = std::str::from_utf8(bytes).map_err(|_| "non-UTF8 X.509 time".to_owned())?;
    // The fields below are cut at fixed byte offsets, which only fall between characters when
    // every character is one byte.
    if !s.is_ascii() {
        return Err("non-ASCII X.509 time".to_owned());
    }
    let (year, month, day, hour, min, sec) = match tag {
        0x17 if s.len() >= 12 => {
            let yy: i32 = s[0..2].parse().map_err(|_| "bad UTCTime year".to_owned())?;
            let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            (
                year,
                parse_u32(&s[2..4])?,
                parse_u32(&s[4..6])?,
                parse_u32(&s[6..8])?,
                parse_u32(&s[8..10])?,
                parse_u32(&s[10..12])?,
            )
        }
        0x18 if s.len() >= 14 => (
            s[0..4]
                .parse()
                .map_err(|_| "bad GeneralizedTime year".to_owned())?,
            parse_u32(&s[4..6])?,
            parse_u32(&s[6..8])?,
            parse_u32(&s[8..10])?,
            parse_u32(&s[10..12])?,
            parse_u32(&s[12..14])?,
        ),
        _ => return Err("unsupported X.509 time format".to_owned()),
    };
    let text = format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02} UTC");
    let epoch = civil_to_unix_secs(year, month, day, hour, min, sec);
    Ok(((text, epoch), rest))
}

fn extract_san_dns_from_extensions(ext_wrapper: &[u8], out: &mut Vec<String>) {
    // OID subjectAltName = 55 1D 11
    const SAN_OID: [u8; 3] = [0x55, 0x1D, 0x11];
    let Ok((mut exts_seq, _)) = read_tlv(ext_wrapper, 0x30) else {
        return;
    };

    while let Ok((ext_body, next_ext)) = read_tlv(exts_seq, 0x30) {
        if let Ok((oid, mut rest)) = read_tlv(ext_body, 0x06)
            && oid == SAN_OID
        {
            // Optional critical BOOLEAN (`0x01`)
            if rest.first().copied() == Some(0x01)
                && let Ok((_, after_bool)) = read_tlv(rest, 0x01)
            {
                rest = after_bool;
            }
            if let Ok((octets, _)) = read_tlv(rest, 0x04)
                && let Ok((mut names_seq, _)) = read_tlv(octets, 0x30)
            {
                while let Ok((tag, val, next_name)) = read_any_tlv(names_seq) {
                    if tag == 0x82 {
                        let dns = String::from_utf8_lossy(val).into_owned();
                        if !dns.is_empty() && !out.contains(&dns) {
                            out.push(dns);
                        }
                    }
                    names_seq = next_name;
                }
            }
        }
        exts_seq = next_ext;
    }
}

fn parse_u32(s: &str) -> Result<u32, String> {
    s.parse().map_err(|_| "bad X.509 time component".to_owned())
}

fn civil_to_unix_secs(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> i64 {
    // Howard Hinnant's civil-from-days inverse algorithm (UTC).
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * SECS_PER_DAY + i64::from(hour) * 3_600 + i64::from(min) * 60 + i64::from(sec)
}

fn format_colon_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (idx, b) in bytes.iter().enumerate() {
        if idx > 0 {
            out.push(':');
        }
        let _ = write!(out, "{b:02X}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::parse_x509_time;

    fn time_tlv(tag: u8, text: &str) -> Vec<u8> {
        let mut der = vec![tag, u8::try_from(text.len()).unwrap()];
        der.extend_from_slice(text.as_bytes());
        der
    }

    #[test]
    fn utc_time_whose_year_cut_splits_a_letter_is_refused() {
        // Byte 2 falls inside the "ş".
        let der = time_tlv(0x17, "2ş0101000000Z");
        assert_eq!(
            parse_x509_time(&der).err(),
            Some("non-ASCII X.509 time".to_owned())
        );
    }

    #[test]
    fn generalized_time_whose_year_cut_splits_a_letter_is_refused() {
        // Byte 4 falls inside the "ş".
        let der = time_tlv(0x18, "202ş0101000000Z");
        assert_eq!(
            parse_x509_time(&der).err(),
            Some("non-ASCII X.509 time".to_owned())
        );
    }
}
