//! Pure-Rust offline `.env` diff and template validator with strict secret redaction.
//!
//! Architectural privacy guarantee: parsed entries store ONLY key names and character lengths
//! (`set (N chars)` or `empty`); raw values are discarded immediately during parsing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

/// Hard file size limit (512 KiB) when reading local `.env` files.
pub const MAX_ENV_FILE_BYTES: u64 = 512 * 1024;

/// Keywords that mark an environment variable key as sensitive.
const SENSITIVE_KEYWORDS: &[&str] = &[
    "KEY",
    "SECRET",
    "TOKEN",
    "PASS",
    "PWD",
    "AUTH",
    "CRED",
    "PRIVATE",
    "DSN",
    "DATABASE_URL",
    "COOKIE",
    "JWT",
    "BEARER",
    "CERT",
    "SALT",
    "API",
];

/// Classification of one `.env` validation or diff finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EnvFindingKind {
    /// Present in `.env.example` template but missing from `.env`.
    Missing,
    /// Key exists with an empty value.
    Empty,
    /// Key appears more than once in the same file.
    Duplicate,
    /// Malformed syntax line (line number only, raw content never stored).
    Invalid,
    /// Present in `.env` but absent from `.env.example`.
    Extra,
}

impl EnvFindingKind {
    /// Short uppercase badge for rows and reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Missing => "MISSING",
            Self::Empty => "EMPTY",
            Self::Duplicate => "DUPLICATE",
            Self::Invalid => "INVALID",
            Self::Extra => "EXTRA",
        }
    }
}

/// One privacy-safe `.env` finding (never contains any raw secret value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvFinding {
    /// Finding category.
    pub kind: EnvFindingKind,
    /// Key name (or `line N` for malformed syntax lines).
    pub key: String,
    /// Redacted detail string (`set (N chars)`, `empty`, line number, etc.).
    pub detail: String,
    /// True when the key matches sensitive keyword rules.
    pub sensitive: bool,
}

/// Redacted summary of one parsed `.env` document (zero raw values stored).
#[derive(Clone, Debug, Default)]
pub struct ParsedEnvDoc {
    /// Map of key -> character length of its value (`0` means empty).
    pub keys: BTreeMap<String, usize>,
    /// Keys defined more than once in the document.
    pub duplicates: Vec<String>,
    /// 1-based line numbers with invalid syntax.
    pub invalid_lines: Vec<usize>,
}

/// Complete redacted diff and validation report.
#[derive(Clone, Debug)]
pub struct EnvDiffReport {
    /// True when two inputs (`.env` vs `.env.example`) were compared.
    pub compared_pair: bool,
    /// Number of unique keys in the primary `.env`.
    pub env_key_count: usize,
    /// Number of unique keys in the template `.env.example` (0 in single-file mode).
    pub template_key_count: usize,
    /// Ordered list of findings (zero raw values).
    pub findings: Vec<EnvFinding>,
    /// Sorted list of keys missing from `.env` (for stub generation).
    pub missing_keys: Vec<String>,
}

impl EnvDiffReport {
    /// Generates a stub containing only `MISSING_KEY=` lines (never any secret values).
    #[must_use]
    pub fn missing_keys_stub(&self) -> String {
        if self.missing_keys.is_empty() {
            return "# All template keys are present".to_owned();
        }
        let mut out = String::new();
        for key in &self.missing_keys {
            let _ = writeln!(out, "{key}=");
        }
        out.trim_end().to_owned()
    }

    /// Generates a fully redacted validation and diff report.
    #[must_use]
    pub fn format_redacted_report(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Flash Offline .env Redacted Report");
        if self.compared_pair {
            let _ = writeln!(
                out,
                "Keys: {} in .env, {} in template",
                self.env_key_count, self.template_key_count
            );
        } else {
            let _ = writeln!(
                out,
                "Keys: {} in .env (single-file check)",
                self.env_key_count
            );
        }
        let _ = writeln!(out, "Findings: {}", self.findings.len());
        if !self.findings.is_empty() {
            let _ = writeln!(out);
            for f in &self.findings {
                let sens = if f.sensitive { " [SENSITIVE]" } else { "" };
                let _ = writeln!(out, "[{}] {}{} ({})", f.kind.label(), f.key, sens, f.detail);
            }
        }
        out.trim_end().to_owned()
    }
}

/// Returns true when `key` matches any sensitive environment variable keyword.
#[must_use]
pub fn is_sensitive_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    SENSITIVE_KEYWORDS.iter().any(|kw| upper.contains(kw))
}

/// Parses raw `.env` text into a privacy-safe `ParsedEnvDoc` (raw values are immediately dropped).
#[must_use]
pub fn parse_env_text(text: &str) -> ParsedEnvDoc {
    let mut doc = ParsedEnvDoc::default();
    let mut seen_dups = BTreeSet::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed
            .strip_prefix("export ")
            .map_or(trimmed, str::trim_start);
        let Some((key_raw, val_raw)) = body.split_once('=') else {
            doc.invalid_lines.push(line_no);
            continue;
        };
        let key = key_raw.trim();
        if !is_valid_env_key(key) {
            doc.invalid_lines.push(line_no);
            continue;
        }
        let val_len = unquoted_value_len(val_raw.trim());
        if doc.keys.contains_key(key) && seen_dups.insert(key.to_owned()) {
            doc.duplicates.push(key.to_owned());
        }
        doc.keys.insert(key.to_owned(), val_len);
    }
    doc
}

fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn unquoted_value_len(val: &str) -> usize {
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        return val[1..val.len() - 1].chars().count();
    }
    // Strip inline `# comment` only when preceded by whitespace.
    let without_comment = val.find(" #").map_or(val, |pos| val[..pos].trim_end());
    without_comment.chars().count()
}

/// Compares parsed `.env` against an optional `.env.example` template, emitting redacted findings.
#[must_use]
pub fn validate_and_diff(
    env_doc: &ParsedEnvDoc,
    template_doc: Option<&ParsedEnvDoc>,
) -> EnvDiffReport {
    let mut findings = Vec::new();
    let mut missing_keys = Vec::new();

    if let Some(tpl) = template_doc {
        for key in tpl.keys.keys() {
            if !env_doc.keys.contains_key(key) {
                missing_keys.push(key.clone());
                findings.push(EnvFinding {
                    kind: EnvFindingKind::Missing,
                    key: key.clone(),
                    detail: "defined in template, missing in .env".to_owned(),
                    sensitive: is_sensitive_key(key),
                });
            }
        }
    }

    for (key, &len) in &env_doc.keys {
        if len == 0 {
            findings.push(EnvFinding {
                kind: EnvFindingKind::Empty,
                key: key.clone(),
                detail: "empty".to_owned(),
                sensitive: is_sensitive_key(key),
            });
        }
    }

    for dup in &env_doc.duplicates {
        findings.push(EnvFinding {
            kind: EnvFindingKind::Duplicate,
            key: dup.clone(),
            detail: "duplicate key in .env".to_owned(),
            sensitive: is_sensitive_key(dup),
        });
    }

    for &line_no in &env_doc.invalid_lines {
        findings.push(EnvFinding {
            kind: EnvFindingKind::Invalid,
            key: format!("line {line_no}"),
            detail: "malformed KEY=VALUE syntax".to_owned(),
            sensitive: false,
        });
    }

    if let Some(tpl) = template_doc {
        for (key, &len) in &env_doc.keys {
            if !tpl.keys.contains_key(key) {
                let status = format_redacted_value(len);
                findings.push(EnvFinding {
                    kind: EnvFindingKind::Extra,
                    key: key.clone(),
                    detail: format!("not in template, {status}"),
                    sensitive: is_sensitive_key(key),
                });
            }
        }
    }

    EnvDiffReport {
        compared_pair: template_doc.is_some(),
        env_key_count: env_doc.keys.len(),
        template_key_count: template_doc.map_or(0, |t| t.keys.len()),
        findings,
        missing_keys,
    }
}

/// Formats a redacted value summary (`set (N chars)` or `empty`).
#[must_use]
pub fn format_redacted_value(char_len: usize) -> String {
    if char_len == 0 {
        "empty".to_owned()
    } else {
        format!("set ({char_len} chars)")
    }
}

/// Evaluates either a safe local file pair (`path1 | path2`), inline `---` split text, or single `.env` text.
///
/// # Errors
/// Returns an error string when a local file path fails safety checks (traversal, symlink, size > 512 KiB, or missing).
pub fn evaluate_query(raw: &str) -> Result<EnvDiffReport, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty .env input".to_owned());
    }

    // Mode 1: local file pair `path1 | path2` when no `=` appears on the line.
    if !trimmed.contains('=')
        && let Some((left_raw, right_raw)) = trimmed.split_once('|')
    {
        let left_path = PathBuf::from(left_raw.trim().trim_matches(['"', '\'']));
        let right_path = PathBuf::from(right_raw.trim().trim_matches(['"', '\'']));
        let env_text = read_safe_env_file(&left_path, ".env")?;
        let tpl_text = read_safe_env_file(&right_path, "template")?;
        let env_doc = parse_env_text(&env_text);
        let tpl_doc = parse_env_text(&tpl_text);
        return Ok(validate_and_diff(&env_doc, Some(&tpl_doc)));
    }

    // Mode 2: inline `.env` (and optional `---` separator for `.env.example`).
    let expanded = if trimmed.contains('\n') {
        trimmed.replace("\r\n", "\n")
    } else {
        trimmed.replace("\\n", "\n")
    };

    if let Some((env_part, tpl_part)) = split_inline_separator(&expanded) {
        let env_doc = parse_env_text(env_part);
        let tpl_doc = parse_env_text(tpl_part);
        Ok(validate_and_diff(&env_doc, Some(&tpl_doc)))
    } else {
        let env_doc = parse_env_text(&expanded);
        Ok(validate_and_diff(&env_doc, None))
    }
}

fn split_inline_separator(text: &str) -> Option<(&str, &str)> {
    if let Some((a, b)) = text.split_once("\n---\n") {
        return Some((a, b));
    }
    text.split_once("---")
}

/// Reads a regular non-symlink local `.env` file up to `MAX_ENV_FILE_BYTES`, refusing `..` traversal.
///
/// # Errors
/// Returns an error if the path contains `..`, is a symlink, is not a file, or exceeds 512 KiB.
pub fn read_safe_env_file(path: &Path, label: &str) -> Result<String, String> {
    if path.as_os_str().is_empty() {
        return Err(format!("{label} path is empty"));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{label} path cannot contain parent traversal (..)"));
    }
    let meta = fs::symlink_metadata(path)
        .map_err(|_| format!("{label} file not found: {}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{label} file cannot be a symlink"));
    }
    if !meta.is_file() {
        return Err(format!("{label} path is not a regular file"));
    }
    if meta.len() > MAX_ENV_FILE_BYTES {
        return Err(format!("{label} file exceeds 512 KiB safety limit"));
    }
    let file = File::open(path).map_err(|_| format!("Unable to read {label} file"))?;
    let mut buf = Vec::new();
    file.take(MAX_ENV_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| format!("Unable to read {label} file"))?;
    if buf.len() as u64 > MAX_ENV_FILE_BYTES {
        return Err(format!("{label} file exceeds 512 KiB safety limit"));
    }
    String::from_utf8(buf).map_err(|_| format!("{label} file is not valid UTF-8"))
}
