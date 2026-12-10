//! Pure-Rust RAM-only password entropy, crack-time, and weak-pattern auditor.

use std::collections::HashMap;
use std::fmt::Write as _;

/// Overall password strength classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordStrength {
    /// Under 28 effective bits.
    VeryWeak,
    /// 28 to <40 effective bits.
    Weak,
    /// 40 to <60 effective bits.
    Fair,
    /// 60 to <80 effective bits.
    Strong,
    /// 80+ effective bits.
    VeryStrong,
}

impl PasswordStrength {
    /// Human-readable strength badge.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::VeryWeak => "Very Weak",
            Self::Weak => "Weak",
            Self::Fair => "Fair",
            Self::Strong => "Strong",
            Self::VeryStrong => "Very Strong",
        }
    }
}

/// Safe audit report (strictly NEVER contains the raw password text).
#[derive(Debug, Clone, PartialEq)]
pub struct PasswordAuditReport {
    /// Character count of the audited input.
    pub length: usize,
    /// Detected character pool size.
    pub pool_size: u32,
    /// Raw pool entropy (`log2(pool) * len`).
    pub pool_entropy_bits: f64,
    /// Shannon entropy in bits.
    pub shannon_entropy_bits: f64,
    /// Pattern-penalized effective entropy in bits.
    pub effective_entropy_bits: f64,
    /// Strength tier.
    pub strength: PasswordStrength,
    /// Estimated crack time against online throttled guessing (100/s).
    pub crack_online_throttled: String,
    /// Estimated crack time against offline fast hashing (10B/s).
    pub crack_offline_fast: String,
    /// Estimated crack time against slow KDF (10k/s).
    pub crack_slow_kdf: String,
    /// Detected weakness findings.
    pub findings: Vec<String>,
    /// Actionable improvement recommendations.
    pub suggestions: Vec<String>,
}

const COMMON_PASSWORDS: &[&str] = &[
    "password",
    "passw0rd",
    "123456",
    "12345678",
    "123456789",
    "admin",
    "letmein",
    "welcome",
    "qwerty",
    "iloveyou",
    "monkey",
    "dragon",
    "football",
    "superman",
    "trustno1",
    "abc123",
    "root",
];

const KEYBOARD_WALKS: &[&str] = &[
    "qwerty", "qwertz", "azerty", "asdfgh", "asdf", "zxcvbn", "zxcv", "fgğıod", "fggiod", "1qaz",
    "2wsx", "3edc",
];

/// Audits `candidate` strictly in RAM and returns a safe report containing zero raw password text.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "entropy bits and crack-time display calculations"
)]
pub fn audit_password(candidate: &str) -> PasswordAuditReport {
    let chars: Vec<char> = candidate.chars().collect();
    let len = chars.len();
    if len == 0 {
        return PasswordAuditReport {
            length: 0,
            pool_size: 0,
            pool_entropy_bits: 0.0,
            shannon_entropy_bits: 0.0,
            effective_entropy_bits: 0.0,
            strength: PasswordStrength::VeryWeak,
            crack_online_throttled: "instant".to_owned(),
            crack_offline_fast: "instant".to_owned(),
            crack_slow_kdf: "instant".to_owned(),
            findings: vec!["Empty input".to_owned()],
            suggestions: vec!["Type a password to audit in RAM (never saved or logged)".to_owned()],
        };
    }

    let (pool_size, has_lower, has_upper, has_digit, has_symbol) = detect_char_pool(&chars);
    let pool_entropy_bits = f64::from(pool_size).log2() * (len as f64);
    let shannon_entropy_bits = compute_shannon_bits(&chars);

    let (findings, penalty) = detect_weak_patterns(candidate, &chars);
    let mut suggestions = Vec::new();
    if len < 12 {
        suggestions.push("Increase length to at least 14-16 characters".to_owned());
    }
    if !has_upper || !has_lower {
        suggestions.push("Mix uppercase and lowercase letters".to_owned());
    }
    if !has_digit {
        suggestions.push("Add unpredictable digits".to_owned());
    }
    if !has_symbol {
        suggestions.push("Include punctuation or symbols".to_owned());
    }
    if !findings.is_empty() {
        suggestions.push("Use a random passphrase or password manager generator".to_owned());
    }

    let base_bits = pool_entropy_bits.min((shannon_entropy_bits * 1.35).max(16.0));
    let effective_entropy_bits = (base_bits - penalty).max(0.0);

    let strength = if effective_entropy_bits >= 80.0 && len >= 14 {
        PasswordStrength::VeryStrong
    } else if effective_entropy_bits >= 60.0 && len >= 12 {
        PasswordStrength::Strong
    } else if effective_entropy_bits >= 40.0 && len >= 8 {
        PasswordStrength::Fair
    } else if effective_entropy_bits >= 28.0 {
        PasswordStrength::Weak
    } else {
        PasswordStrength::VeryWeak
    };

    let crack_online_throttled = format_crack_time(effective_entropy_bits, 100.0);
    let crack_offline_fast = format_crack_time(effective_entropy_bits, 10_000_000_000.0);
    let crack_slow_kdf = format_crack_time(effective_entropy_bits, 10_000.0);

    PasswordAuditReport {
        length: len,
        pool_size,
        pool_entropy_bits,
        shannon_entropy_bits,
        effective_entropy_bits,
        strength,
        crack_online_throttled,
        crack_offline_fast,
        crack_slow_kdf,
        findings,
        suggestions,
    }
}

/// Formats a clipboard-safe summary that NEVER includes the raw password text.
#[must_use]
pub fn format_safe_audit_summary(report: &PasswordAuditReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Flash Offline Password Audit (Raw password never stored or copied)"
    );
    let _ = writeln!(
        out,
        "Strength: {} | Length: {} chars | Pool: {} | Effective Entropy: {:.1} bits (Shannon: {:.1} bits)",
        report.strength.label(),
        report.length,
        report.pool_size,
        report.effective_entropy_bits,
        report.shannon_entropy_bits,
    );
    let _ = writeln!(
        out,
        "Crack Estimates: Online (100/s) = {} | Slow KDF (10k/s) = {} | Offline Fast (10B/s) = {}",
        report.crack_online_throttled, report.crack_slow_kdf, report.crack_offline_fast,
    );
    if report.findings.is_empty() {
        let _ = writeln!(out, "Findings: None detected");
    } else {
        let _ = writeln!(out, "Findings: {}", report.findings.join("; "));
    }
    if !report.suggestions.is_empty() {
        let _ = writeln!(out, "Suggestions: {}", report.suggestions.join("; "));
    }
    out
}

fn detect_char_pool(chars: &[char]) -> (u32, bool, bool, bool, bool) {
    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;
    let mut has_unicode = false;
    for &c in chars {
        if c.is_ascii_lowercase() {
            has_lower = true;
        } else if c.is_ascii_uppercase() {
            has_upper = true;
        } else if c.is_ascii_digit() {
            has_digit = true;
        } else if c.is_ascii() {
            has_symbol = true;
        } else {
            has_unicode = true;
        }
    }
    let mut pool = 0u32;
    if has_lower {
        pool += 26;
    }
    if has_upper {
        pool += 26;
    }
    if has_digit {
        pool += 10;
    }
    if has_symbol {
        pool += 33;
    }
    if has_unicode {
        pool += 64;
    }
    (pool.max(1), has_lower, has_upper, has_digit, has_symbol)
}

fn detect_weak_patterns(candidate: &str, chars: &[char]) -> (Vec<String>, f64) {
    let lower = candidate.to_lowercase();
    let mut findings = Vec::new();
    let mut penalty = 0.0f64;

    if COMMON_PASSWORDS
        .iter()
        .any(|&w| lower == w || lower.contains(w))
    {
        findings.push("Matches or contains a common leaked password".to_owned());
        penalty += 32.0;
    }
    if KEYBOARD_WALKS.iter().any(|&w| lower.contains(w)) {
        findings.push("Contains a keyboard walk pattern".to_owned());
        penalty += 18.0;
    }
    if has_repeated_run(chars, 3) {
        findings.push("Contains 3+ repeated characters".to_owned());
        penalty += 12.0;
    }
    if has_sequential_run(chars, 4) {
        findings.push("Contains a 4+ sequential character run".to_owned());
        penalty += 14.0;
    }
    if has_year_pattern(chars) {
        findings.push("Contains a calendar year pattern (1990-2029)".to_owned());
        penalty += 10.0;
    }
    (findings, penalty)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Shannon entropy probability calculation"
)]
fn compute_shannon_bits(chars: &[char]) -> f64 {
    let mut counts: HashMap<char, usize> = HashMap::new();
    for &c in chars {
        *counts.entry(c).or_insert(0) += 1;
    }
    let total = chars.len() as f64;
    let h: f64 = counts
        .values()
        .map(|&count| {
            let p = (count as f64) / total;
            -p * p.log2()
        })
        .sum();
    h * total
}

fn has_repeated_run(chars: &[char], min_run: usize) -> bool {
    let mut run = 1usize;
    for pair in chars.windows(2) {
        if pair[0] == pair[1] {
            run += 1;
            if run >= min_run {
                return true;
            }
        } else {
            run = 1;
        }
    }
    false
}

fn has_sequential_run(chars: &[char], min_run: usize) -> bool {
    if chars.len() < min_run {
        return false;
    }
    let mut asc = 1usize;
    let mut desc = 1usize;
    for pair in chars.windows(2) {
        let a = i64::from(pair[0].to_ascii_lowercase() as u32);
        let b = i64::from(pair[1].to_ascii_lowercase() as u32);
        if b == a + 1 {
            asc += 1;
            desc = 1;
        } else if b == a - 1 {
            desc += 1;
            asc = 1;
        } else {
            asc = 1;
            desc = 1;
        }
        if asc >= min_run || desc >= min_run {
            return true;
        }
    }
    false
}

fn has_year_pattern(chars: &[char]) -> bool {
    for win in chars.windows(4) {
        if win.iter().all(char::is_ascii_digit) {
            let text: String = win.iter().collect();
            if let Ok(year) = text.parse::<u32>()
                && (1990..=2029).contains(&year)
            {
                return true;
            }
        }
    }
    false
}

fn format_crack_time(bits: f64, guesses_per_sec: f64) -> String {
    if bits <= 1.0 {
        return "instant".to_owned();
    }
    // Average guesses = 2^(bits - 1)
    let log2_secs = (bits - 1.0) - guesses_per_sec.log2();
    if log2_secs < 0.0 {
        return "instant".to_owned();
    }
    if log2_secs > 42.0 {
        return "centuries+".to_owned();
    }
    let secs = log2_secs.exp2();
    if secs < 60.0 {
        format!("{secs:.0} seconds")
    } else if secs < 3_600.0 {
        format!("{:.0} minutes", secs / 60.0)
    } else if secs < 86_400.0 {
        format!("{:.1} hours", secs / 3_600.0)
    } else if secs < 31_557_600.0 {
        format!("{:.1} days", secs / 86_400.0)
    } else if secs < 3_155_760_000.0 {
        format!("{:.1} years", secs / 31_557_600.0)
    } else {
        "centuries+".to_owned()
    }
}
