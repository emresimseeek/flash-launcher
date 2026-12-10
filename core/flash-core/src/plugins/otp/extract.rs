//! Pure Rust 4 to 8 digit OTP verification code extractor and silent read-only macOS Messages
//! `chat.db` reader.
//!
//! The `chat.db` reader opens the database strictly read-only when already readable, never spawns
//! a subprocess, never triggers an OS permission prompt, and silently returns an empty list on any
//! permission or schema error.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use flash_store::rusqlite::{Connection, OpenFlags};

/// Maximum extracted codes returned from one text payload.
pub const MAX_EXTRACTED_CODES: usize = 4;
/// Default lookback window for recent incoming SMS/iMessage verification codes (15 minutes).
pub const DEFAULT_MESSAGES_WINDOW_SECS: u64 = 15 * 60;
/// Unix timestamp of Apple Core Data epoch `2001-01-01T00:00:00Z`.
const APPLE_EPOCH_UNIX_SECS: i64 = 978_307_200;

/// High-confidence context keywords in English and Turkish verification messages.
const CONTEXT_KEYWORDS: &[&str] = &[
    "code",
    "otp",
    "verification",
    "verify",
    "2fa",
    "mfa",
    "passcode",
    "one-time",
    "onetime",
    "security",
    "login",
    "sign-in",
    "signin",
    "auth",
    "pin",
    "token",
    "confirm",
    "confirmation",
    "doğrulama",
    "dogrulama",
    "kod",
    "kodu",
    "şifre",
    "sifre",
    "onay",
];

/// One verification code extracted from text or a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedOtp {
    /// Raw digits only (4 to 8 ASCII digits).
    pub code: String,
    /// Optional sender or source context label (never raw message body).
    pub source_label: String,
}

/// Extracts likely 4 to 8 digit OTP verification codes from `text`.
///
/// Standalone 6-digit codes (for example `"482910"` or `"482 910"`) are accepted even without
/// surrounding words so copied OTP codes surface immediately. Longer sentences require an OTP
/// context keyword so years, dates, prices, phone numbers, and URLs are ignored.
#[must_use]
pub fn extract_otp_codes(text: &str) -> Vec<ExtractedOtp> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Vec::new();
    }

    // Standalone code (for example copied directly from an authenticator or SMS): "482910" or "482 910".
    if let Some(standalone) = parse_standalone_code(trimmed) {
        return vec![ExtractedOtp {
            code: standalone,
            source_label: String::new(),
        }];
    }

    let lower = trimmed.to_lowercase();
    let has_context = has_otp_context(&lower);
    if !has_context {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();

    for (idx, raw_tok) in tokens.iter().enumerate() {
        if out.len() >= MAX_EXTRACTED_CODES {
            break;
        }
        // Skip URLs, emails, currency amounts, and phone-number prefixes.
        if looks_non_otp_token(raw_tok) {
            continue;
        }

        // Case 1: Split 3+3 code across two whitespace tokens, e.g. "code: 482 910".
        if let Some(next_tok) = tokens.get(idx + 1) {
            let left = strip_token_punct(raw_tok);
            let right = strip_token_punct(next_tok);
            if left.len() == 3
                && right.len() == 3
                && left.bytes().all(|b| b.is_ascii_digit())
                && right.bytes().all(|b| b.is_ascii_digit())
                && !looks_non_otp_token(next_tok)
            {
                let combined = format!("{left}{right}");
                if seen.insert(combined.clone()) {
                    out.push(ExtractedOtp {
                        code: combined,
                        source_label: String::new(),
                    });
                    continue;
                }
            }
        }

        // Case 2: Single token like "123456", "G-482910", "123-456", "(482910)."
        if let Some(code) = extract_token_code(raw_tok)
            && seen.insert(code.clone())
        {
            out.push(ExtractedOtp {
                code,
                source_label: String::new(),
            });
        }
    }

    out
}

fn parse_standalone_code(trimmed: &str) -> Option<String> {
    let mut digits = String::with_capacity(8);
    let mut saw_sep = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            if digits.len() > 8 {
                return None;
            }
        } else if (ch == ' ' || ch == '-') && !saw_sep && !digits.is_empty() {
            saw_sep = true;
        } else {
            return None;
        }
    }
    if (6..=8).contains(&digits.len()) && !is_likely_year(&digits) {
        Some(digits)
    } else {
        None
    }
}

fn has_otp_context(lower: &str) -> bool {
    if CONTEXT_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    // Google-style "G-123456" prefix.
    lower.contains("g-")
}

fn looks_non_otp_token(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.contains("://")
        || trimmed.contains('@')
        || trimmed.contains('/')
        || strip_token_punct(trimmed).contains('.')
    {
        return true;
    }
    if trimmed.starts_with('+')
        || trimmed.starts_with('$')
        || trimmed.starts_with('€')
        || trimmed.starts_with('£')
        || trimmed.starts_with('₺')
    {
        return true;
    }
    false
}

fn strip_token_punct(raw: &str) -> &str {
    raw.trim_matches(|c: char| {
        matches!(
            c,
            '.' | ','
                | ':'
                | ';'
                | '!'
                | '?'
                | '('
                | ')'
                | '['
                | ']'
                | '"'
                | '\''
                | '<'
                | '>'
                | '#'
        )
    })
}

fn extract_token_code(raw: &str) -> Option<String> {
    let cleaned = strip_token_punct(raw);
    if cleaned.is_empty() {
        return None;
    }

    // Handle Google/prefix form like "G-482910" or "C-123456".
    let candidate = if let Some((prefix, rest)) = cleaned.split_once('-') {
        if prefix.len() == 1
            && prefix.bytes().all(|b| b.is_ascii_alphabetic())
            && (4..=8).contains(&rest.len())
            && rest.bytes().all(|b| b.is_ascii_digit())
        {
            return Some(rest.to_owned());
        }
        // Handle split numeric code like "123-456" or "1234-5678".
        if !prefix.is_empty()
            && !rest.is_empty()
            && prefix.bytes().all(|b| b.is_ascii_digit())
            && rest.bytes().all(|b| b.is_ascii_digit())
            && !rest.contains('-')
        {
            let total = prefix.len() + rest.len();
            if (6..=8).contains(&total) {
                return Some(format!("{prefix}{rest}"));
            }
            return None;
        }
        return None;
    } else {
        cleaned
    };

    if !(4..=8).contains(&candidate.len()) || !candidate.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if is_likely_year(candidate) {
        return None;
    }
    Some(candidate.to_owned())
}

fn is_likely_year(digits: &str) -> bool {
    if digits.len() != 4 {
        return false;
    }
    digits
        .parse::<u16>()
        .is_ok_and(|year| (1900..=2099).contains(&year))
}

/// Reads recent incoming verification codes from a macOS Messages `chat.db` SQLite file.
///
/// Opens strictly read-only without prompting or modifying any database file. Returns an empty
/// vector silently whenever the file is missing, unreadable (no Full Disk Access), locked, or has
/// an unexpected schema.
#[must_use]
pub fn read_messages_db_otps(db_path: &Path, now_ms: i64, window_secs: u64) -> Vec<ExtractedOtp> {
    if !db_path.is_file() {
        return Vec::new();
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(conn) = Connection::open_with_flags(db_path, flags) else {
        return Vec::new();
    };
    let _ = conn.busy_timeout(Duration::from_millis(50));
    let _ = conn.execute_batch("PRAGMA query_only = ON;");

    let now_unix_secs = now_ms / 1000;
    let window_i64 = i64::try_from(window_secs).unwrap_or(900);
    let cutoff_apple_secs = now_unix_secs
        .saturating_sub(window_i64)
        .saturating_sub(APPLE_EPOCH_UNIX_SECS);
    let cutoff_apple_nanos = cutoff_apple_secs.saturating_mul(1_000_000_000);

    let sql = "SELECT m.text, COALESCE(h.id, '') \
               FROM message m \
               LEFT JOIN handle h ON h.ROWID = m.handle_id \
               WHERE m.is_from_me = 0 \
                 AND m.text IS NOT NULL \
                 AND ( \
                   (m.date >= 1000000000000 AND m.date >= ?1) \
                   OR (m.date < 1000000000000 AND m.date >= ?2) \
                 ) \
               ORDER BY m.date DESC \
               LIMIT 20";

    let Ok(mut stmt) = conn.prepare(sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([cutoff_apple_nanos, cutoff_apple_secs], |row| {
        let text: String = row.get(0)?;
        let handle: String = row.get(1)?;
        Ok((text, handle))
    }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for entry in rows.flatten() {
        let (text, handle) = entry;
        for mut extracted in extract_otp_codes(&text) {
            if seen.insert(extracted.code.clone()) {
                extracted.source_label = sanitize_sender(&handle);
                out.push(extracted);
                if out.len() >= MAX_EXTRACTED_CODES {
                    return out;
                }
            }
        }
    }
    out
}

fn sanitize_sender(handle: &str) -> String {
    let trimmed = handle.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for ch in trimmed.chars().take(40) {
        if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}
