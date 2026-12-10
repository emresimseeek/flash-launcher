//! RFC 9562 UUID v4 and v7 generation.

use std::fmt::Write;

use super::random::ByteSource;

/// Letter case for formatted UUID hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UuidCase {
    /// Lower-case hex (`a`..`f`).
    Lower,
    /// Upper-case hex (`A`..`F`).
    Upper,
}

/// Generates an RFC 9562 UUID v4 string (`8-4-4-4-12`) in `case` into `out`.
pub(crate) fn generate_v4(src: &mut impl ByteSource, case: UuidCase, out: &mut String) {
    let mut bytes = [0u8; 16];
    src.fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes, case, out);
}

/// Generates a lower-case RFC 9562 UUID v7 string (`8-4-4-4-12`) into `out`.
///
/// Uses no sub-millisecond counter because one UUID is made per activation; two UUIDs generated
/// within the same millisecond are not ordered relative to each other.
pub(crate) fn generate_v7(now_ms: i64, src: &mut impl ByteSource, out: &mut String) {
    let ts = u64::try_from(now_ms).unwrap_or(0);
    let ts_bytes = ts.to_be_bytes();
    let mut bytes = [0u8; 16];
    bytes[..6].copy_from_slice(&ts_bytes[2..8]);
    src.fill(&mut bytes[6..]);
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes, UuidCase::Lower, out);
}

fn format_uuid(b: &[u8; 16], case: UuidCase, out: &mut String) {
    out.clear();
    match case {
        UuidCase::Lower => {
            let _ = write!(
                out,
                "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                b[0],
                b[1],
                b[2],
                b[3],
                b[4],
                b[5],
                b[6],
                b[7],
                b[8],
                b[9],
                b[10],
                b[11],
                b[12],
                b[13],
                b[14],
                b[15],
            );
        }
        UuidCase::Upper => {
            let _ = write!(
                out,
                "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
                b[0],
                b[1],
                b[2],
                b[3],
                b[4],
                b[5],
                b[6],
                b[7],
                b[8],
                b[9],
                b[10],
                b[11],
                b[12],
                b[13],
                b[14],
                b[15],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{UuidCase, generate_v4, generate_v7};
    use crate::devtools::random::RandomStream;
    use crate::devtools::random::tests::TEST_KEY;

    fn assert_uuid_shape(s: &str, expected_version: char) {
        assert_eq!(s.len(), 36);
        let bytes = s.as_bytes();
        assert_eq!(bytes[8], b'-');
        assert_eq!(bytes[13], b'-');
        assert_eq!(bytes[18], b'-');
        assert_eq!(bytes[23], b'-');
        for (i, &b) in bytes.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                continue;
            }
            assert!(
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
                "non-lowercase hex at {i}: {s}"
            );
        }
        assert_eq!(s.as_bytes()[14] as char, expected_version);
        assert!(matches!(s.as_bytes()[19] as char, '8' | '9' | 'a' | 'b'));
    }

    #[test]
    fn v4_has_valid_version_variant_and_shape_across_10000_draws() {
        let stream = RandomStream::new(TEST_KEY);
        let mut out = String::new();
        for _ in 0..10_000 {
            let mut reader = stream.made_reader();
            generate_v4(&mut reader, UuidCase::Lower, &mut out);
            assert_uuid_shape(&out, '4');
        }
    }

    #[test]
    fn v7_encodes_clock_ms_and_valid_bits_across_10000_draws() {
        let stream = RandomStream::new(TEST_KEY);
        let mut out = String::new();
        let base_ms: i64 = 1_735_689_600_123;
        for i in 0..10_000_i64 {
            let ts = base_ms + i;
            let mut reader = stream.made_reader();
            generate_v7(ts, &mut reader, &mut out);
            assert_uuid_shape(&out, '7');
            let prefix_hex = format!("{}{}", &out[0..8], &out[9..13]);
            let parsed = u64::from_str_radix(&prefix_hex, 16).expect("valid 48-bit hex");
            assert_eq!(parsed, u64::try_from(ts).expect("positive ms"));
        }
    }
}
