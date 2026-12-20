//! Tier 2 AI cleanup prompt construction, output safety validation, bilingual Whisper prompt
//! generation, and latency-bounded local/Flash AI execution.
//!
//! Spoken text, prompts, and model replies are never logged.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use flash_ai::{
    AiMessageInput, AiProviderConfig, AiProviderKind, AiRequest, AiRole, ReasoningEffort,
    stream_chat_with_timeouts,
};
use flash_http::HttpTimeouts;

use super::styling::DictationStyle;
use super::vocabulary::{DEFAULT_VOCABULARY, is_turkish_locale, turkish_fold};

/// Maximum length of the bilingual prompt handed to `whisper-cli --prompt`.
pub const MAX_WHISPER_PROMPT_CHARS: usize = 550;

/// Strict latency budget for post-dictation AI cleanup so dictation always feels instant.
pub const AI_CLEANUP_CONNECT_TIMEOUT: Duration = Duration::from_millis(800);
/// Total deadline for post-dictation AI cleanup.
pub const AI_CLEANUP_TOTAL_TIMEOUT: Duration = Duration::from_millis(2_500);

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

/// Chatty prefixes models sometimes emit despite instructions; any match rejects the rewrite.
const REJECTED_PREFIXES: &[&str] = &[
    "here is",
    "here's",
    "corrected:",
    "corrected text:",
    "düzeltilmiş:",
    "düzeltilmiş metin:",
    "sure,",
    "sure!",
    "certainly",
    "of course",
    "note:",
    "not:",
    "output:",
    "çıktı:",
    "açıklama:",
    "tabii",
];

/// Resolved AI target passed from `AiService` into `DictationService`.
#[derive(Debug, Clone)]
pub struct DictationAiTarget {
    /// Selected HTTP provider (never CLI).
    pub provider: AiProviderKind,
    /// Selected model id.
    pub model: String,
    /// Provider connection config (may hold API key in memory only).
    pub cfg: AiProviderConfig,
}

/// Builds a concise, deterministic `(system_prompt, user_prompt)` pair for fixing STT errors.
#[must_use]
pub fn build_cleanup_prompts(
    text: &str,
    style: DictationStyle,
    language: &str,
    vocabulary: &[String],
    context_terms: &[String],
) -> (String, String) {
    let hints = effective_terms(vocabulary, context_terms, language, 48).join(", ");
    let is_tr = is_turkish_locale(language);
    let system_prompt = if is_tr {
        format!(
            "Sen bir konuşma-metin (STT) düzeltme asistanısın. Yalnızca ses tanımada yanlış yazılan \
             yazılım, ağ ve teknik terimleri (ör. {hints}) bağlama göre düzelt. Dili, Türkçe \
             ekleri, anlamı ve üslubu ({}) koru. Açıklama, tırnak veya ön ek yazma; sadece \
             düzeltilmiş metni döndür.",
            style.as_str()
        )
    } else {
        format!(
            "You fix speech-to-text recognition errors only. Correct misheard software, \
             networking, and technical terms (e.g. {hints}) using context while preserving the \
             original language, grammar, suffixes, meaning, and {} style. Do not add explanations, \
             quotes, or prefixes. Output only the corrected text.",
            style.as_str()
        )
    };
    (system_prompt, text.trim().to_owned())
}

/// Validates a model-produced cleanup candidate against the original transcript.
///
/// Returns `Some(cleaned)` when safe to apply, or `None` if empty, chatty, or drifted in length.
#[must_use]
pub fn validate_cleanup_output(original: &str, candidate: &str) -> Option<String> {
    let orig = original.trim();
    if orig.is_empty() {
        return None;
    }
    let stripped = strip_safe_wrapper(candidate.trim());
    if stripped.is_empty() {
        return None;
    }
    let lower = turkish_fold(stripped, true);
    if REJECTED_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return None;
    }
    let orig_chars = orig.chars().count();
    let cand_chars = stripped.chars().count();
    if orig_chars >= 12 {
        // Reject severe truncation (< 0.4x) or hallucinated expansion (> 1.9x) without floats.
        if cand_chars * 10 < orig_chars * 4 || cand_chars * 10 > orig_chars * 19 {
            return None;
        }
    } else if cand_chars * 10 > orig_chars.max(1) * 25 {
        return None;
    }
    // Reject unexpected extra paragraphs/lines if the user spoke a single line.
    if !orig.contains('\n') && stripped.lines().count() > 2 {
        return None;
    }
    Some(stripped.to_owned())
}

fn strip_safe_wrapper(raw: &str) -> &str {
    let mut s = raw.trim();
    if let Some(inner) = s
        .strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
    {
        let trimmed = inner.trim();
        // Drop optional single-word language fence tag on first line.
        if let Some((first, rest)) = trimmed.split_once('\n') {
            let tag = first.trim();
            if !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                s = rest.trim();
            } else {
                s = trimmed;
            }
        } else {
            s = trimmed;
        }
    }
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('`') && s.ends_with('`')))
    {
        let inner = &s[1..s.len() - 1];
        if !inner.is_empty() && !inner.contains('\n') {
            s = inner.trim();
        }
    }
    s
}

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

/// Runs a latency-bounded chat completion for dictation cleanup via `flash_ai`.
///
/// Returns `None` on timeout, error, or empty reply. Never logs prompts or outputs.
#[must_use]
pub fn run_ai_cleanup_blocking(
    target: &DictationAiTarget,
    system_prompt: &str,
    user_prompt: &str,
    total_timeout: Duration,
) -> Option<String> {
    if target.provider.is_cli() || user_prompt.trim().is_empty() {
        return None;
    }
    let req = AiRequest {
        provider: target.provider,
        model: target.model.clone(),
        system_prompt: system_prompt.to_owned(),
        messages: vec![AiMessageInput {
            role: AiRole::User,
            content: user_prompt.to_owned(),
            image: None,
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        }],
        tools: Vec::new(),
        temperature: 0.0,
        reasoning_effort: ReasoningEffort::Low,
    };
    let cancel = AtomicBool::new(false);
    let mut text = String::new();
    let timeouts = HttpTimeouts {
        connect: AI_CLEANUP_CONNECT_TIMEOUT.min(total_timeout),
        total: total_timeout,
    };
    let res = stream_chat_with_timeouts(&req, &target.cfg, timeouts, &cancel, |chunk| {
        if text.len() + chunk.len() > 8192 {
            return false;
        }
        text.push_str(chunk);
        true
    });
    match res {
        Ok(_) if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_filters_cleanup_outputs() {
        assert_eq!(
            validate_cleanup_output(
                "lazer bir tarafında engin x keş temizlenmiyor",
                "Layer 1 tarafında Nginx cache temizlenmiyor"
            )
            .as_deref(),
            Some("Layer 1 tarafında Nginx cache temizlenmiyor")
        );
        assert_eq!(
            validate_cleanup_output("lazer bir nginx cache", "\"Layer 1 Nginx cache\"").as_deref(),
            Some("Layer 1 Nginx cache")
        );
        assert_eq!(
            validate_cleanup_output(
                "lazer bir nginx cache",
                "Here is the corrected text: Layer 1 Nginx cache"
            ),
            None
        );
        assert_eq!(
            validate_cleanup_output(
                "düzeltilmiş halini kontrol et",
                "Düzeltilmiş metin: kontrol et"
            ),
            None
        );
        assert_eq!(
            validate_cleanup_output("lazer bir enciniks keş", "Çıktı: Layer 1 Nginx cache"),
            None
        );
        assert_eq!(
            validate_cleanup_output("this is a reasonably long spoken sentence", "short"),
            None
        );
        assert_eq!(validate_cleanup_output("hello", "   "), None);
    }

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
