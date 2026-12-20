//! Tier 2 dictation term selection and bilingual Whisper prompt generation.
//!
//! Spoken text, context hints, and prompts are never logged.

use super::vocabulary::{DEFAULT_VOCABULARY, is_turkish_locale, turkish_fold};

/// Maximum length of the bilingual prompt handed to `whisper-cli --prompt`.
pub const MAX_WHISPER_PROMPT_CHARS: usize = 550;

/// High-frequency bilingual developer terms placed ahead of generic vocabulary in Whisper prompts.
const PRIORITY_TECH_TERMS: &[&str] = &[
    "Nginx",
    "cache",
    "Layer 1",
    "Layer 2",
    "Layer 3",
    "Layer 4",
    "Layer 7",
    "Docker",
    "Kubernetes",
    "Redis",
    "Tailscale",
    "Cloudflare",
    "SQLite",
    "PostgreSQL",
    "GraphQL",
    "gRPC",
    "REST",
    "API",
    "HTTP/2",
    "HTTP/3",
    "SSH",
    "TLS",
    "mTLS",
    "webhook",
    "endpoint",
    "payload",
    "middleware",
    "worktree",
    "rebase",
    "hotfix",
    "rollback",
    "localhost",
    "reverse proxy",
    "GitHub",
    "Rust",
    "SwiftUI",
    "TypeScript",
    "NativeAOT",
    "macOS",
    "WinUI",
];

/// Deduplicates user custom terms, transient context terms, priority dev terms, and built-in
/// vocabulary in priority order, capped at `limit`.
#[must_use]
pub fn effective_terms(
    custom_vocab: &[String],
    context_terms: &[String],
    language: &str,
    limit: usize,
) -> Vec<String> {
    let is_tr = is_turkish_locale(language);
    let mut out = Vec::with_capacity(limit.min(128));
    let mut seen = Vec::with_capacity(limit.min(128));
    let mut push = |raw: &str| {
        if out.len() >= limit {
            return;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = turkish_fold(trimmed, is_tr);
        if !seen.iter().any(|existing: &String| existing == &key) {
            seen.push(key);
            out.push(trimmed.to_owned());
        }
    };
    for term in custom_vocab {
        push(term);
    }
    for term in context_terms {
        push(term);
    }
    for &term in PRIORITY_TECH_TERMS {
        push(term);
    }
    for &term in DEFAULT_VOCABULARY {
        push(term);
    }
    out
}

/// Builds a concise bilingual `--prompt` string for `whisper-cli`, prioritizing user and context terms.
#[must_use]
pub fn build_whisper_prompt(language: &str, terms: &[String]) -> String {
    let header = if is_turkish_locale(language) {
        "Türkçe ve İngilizce yazılım terimleri: "
    } else {
        "Software and technical terms: "
    };
    let mut out = String::from(header);
    let mut first = true;
    for term in terms {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            continue;
        }
        let sep = if first { "" } else { ", " };
        let needed = sep.chars().count() + trimmed.chars().count();
        if out.chars().count() + needed > MAX_WHISPER_PROMPT_CHARS {
            break;
        }
        out.push_str(sep);
        out.push_str(trimmed);
        first = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_prompt_prioritizes_custom_and_context_terms_within_cap() {
        let custom = vec!["Kaneo".to_owned(), "FlashLauncher".to_owned()];
        let ctx = vec!["Valkey".to_owned(), "kaneo".to_owned()];
        let terms = effective_terms(&custom, &ctx, "tr-TR", 100);
        assert_eq!(terms[0], "Kaneo");
        assert_eq!(terms[1], "FlashLauncher");
        assert_eq!(terms[2], "Valkey");
        assert!(terms.len() <= 100);

        let prompt = build_whisper_prompt("tr-TR", &terms);
        assert!(
            prompt
                .starts_with("Türkçe ve İngilizce yazılım terimleri: Kaneo, FlashLauncher, Valkey")
        );
        assert!(prompt.chars().count() <= MAX_WHISPER_PROMPT_CHARS);
    }
}
