//! RFC-compliant `mailto:`, `tel:`, and `facetime:` link builders for contact values.

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Extracts a dialable telephone target from `raw` for `tel:` and `facetime:`.
///
/// Keeps ASCII digits and at most one leading `'+'` so spaces, dashes, and parentheses do not reach
/// a URL. Returns `None` when `raw` holds a service code character (`'*'` or `'#'`) or has no
/// ASCII digits, leaving the row with Copy only.
#[must_use]
pub fn tel_target(raw: &str) -> Option<String> {
    if raw.contains('*') || raw.contains('#') {
        return None;
    }
    let trimmed = raw.trim_start();
    let mut digits = String::with_capacity(trimmed.len());
    let mut has_digit = false;
    if trimmed.starts_with('+') {
        digits.push('+');
    }
    for byte in trimmed.bytes() {
        if byte.is_ascii_digit() {
            digits.push(char::from(byte));
            has_digit = true;
        }
    }
    has_digit.then_some(digits)
}

/// Formats an RFC 3966-compatible `tel:` URL, or `None` for service codes and digitless values.
#[must_use]
pub fn tel_url(raw: &str) -> Option<String> {
    tel_target(raw).map(|target| format!("tel:{target}"))
}

/// Formats a `facetime:` URL for a phone number, or `None` for service codes and digitless values.
#[must_use]
pub fn facetime_phone_url(raw: &str) -> Option<String> {
    tel_target(raw).map(|target| format!("facetime:{target}"))
}

/// Formats an RFC 6068 `mailto:` URL, percent-encoding every byte outside RFC 3986 unreserved and `@`.
#[must_use]
pub fn mailto_url(raw: &str) -> String {
    let mut out = String::with_capacity("mailto:".len() + raw.len());
    out.push_str("mailto:");
    push_encoded_email(raw, &mut out);
    out
}

/// Formats a `facetime:` URL for an email address with the same safe encoding as `mailto:`.
#[must_use]
pub fn facetime_email_url(raw: &str) -> String {
    let mut out = String::with_capacity("facetime:".len() + raw.len());
    out.push_str("facetime:");
    push_encoded_email(raw, &mut out);
    out
}

fn push_encoded_email(raw: &str, out: &mut String) {
    for byte in raw.as_bytes() {
        if is_email_unreserved(*byte) {
            out.push(char::from(*byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(*byte >> 4)]));
            out.push(char::from(HEX[usize::from(*byte & 0x0F)]));
        }
    }
}

const fn is_email_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'@')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mailto_percent_encodes_the_address() {
        let cases = [
            ("ada@example.com", "mailto:ada@example.com"),
            ("ada+work@example.com", "mailto:ada%2Bwork@example.com"),
            ("ada%20@example.com", "mailto:ada%2520@example.com"),
            (
                "ada lovelace@example.com",
                "mailto:ada%20lovelace@example.com",
            ),
            (
                "ada?x=1#y@example.com",
                "mailto:ada%3Fx%3D1%23y@example.com",
            ),
            ("ümit@örnek.com", "mailto:%C3%BCmit@%C3%B6rnek.com"),
        ];
        for (input, want) in cases {
            assert_eq!(mailto_url(input), want, "input={input}");
            let suffix = &want["mailto:".len()..];
            assert_eq!(facetime_email_url(input), format!("facetime:{suffix}"));
        }
    }

    #[test]
    fn tel_keeps_digits_and_the_leading_plus() {
        assert_eq!(
            tel_url("+90 (555) 123 45 67").as_deref(),
            Some("tel:+905551234567")
        );
        assert_eq!(
            tel_url("  1-408-555-5555").as_deref(),
            Some("tel:14085555555")
        );
        assert_eq!(tel_url("++44 20+7946").as_deref(), Some("tel:+44207946"));
        assert_eq!(
            facetime_phone_url("+1 (408) 555-1234").as_deref(),
            Some("facetime:+14085551234")
        );
        assert_eq!(tel_url("*67 555 1234"), None);
        assert_eq!(tel_url("555#1234"), None);
        assert_eq!(tel_url("no-digits"), None);
        assert_eq!(tel_url("+"), None);
    }
}
