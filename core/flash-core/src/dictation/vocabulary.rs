//! Offline Dictation technical vocabulary canonicalizer.
//!
//! Applies 50+ built-in developer/technical defaults plus user-defined custom vocabulary terms
//! with case-insensitive ASCII word-boundary matching so spoken technical phrases land with
//! exact casing (e.g. `"graphql"` -> `"GraphQL"`, `"macos"` -> `"macOS"`, `"sqlite"` -> `"SQLite"`).

/// Curated 56-term technical default vocabulary shipped with Flash Dictation.
pub const DEFAULT_VOCABULARY: &[&str] = &[
    "API",
    "APIs",
    "AppKit",
    "async",
    "await",
    "AWS",
    "Cargo",
    "ChaCha20",
    "CI/CD",
    "CLI",
    "Cloudflare",
    "CSS",
    "Docker",
    "enum",
    "FFI",
    "GitHub",
    "GitLab",
    "Go",
    "GraphQL",
    "gRPC",
    "HTML",
    "HTTP",
    "HTTPS",
    "iOS",
    "JSON",
    "JWT",
    "Keychain",
    "Kubernetes",
    "Linux",
    "LLM",
    "localhost",
    "macOS",
    "Markdown",
    "MCP",
    "Metal",
    "mutex",
    "Next.js",
    "Node.js",
    "OAuth",
    "Ollama",
    "OpenAI",
    "PostgreSQL",
    "PR",
    "Python",
    "React",
    "Redis",
    "REST",
    "Rust",
    "SDK",
    "SQL",
    "SQLite",
    "SSH",
    "stderr",
    "stdout",
    "struct",
    "Swift",
    "SwiftUI",
    "TCP",
    "TOML",
    "TypeScript",
    "UDP",
    "URL",
    "UTF-8",
    "WASM",
    "WebAssembly",
    "WebSocket",
    "Whisper",
    "WinUI",
    "Xcode",
    "YAML",
];

/// Applies built-in technical defaults and user custom vocabulary to `text`.
///
/// User custom terms take precedence over built-in defaults when both match the same lowercase
/// form. Longest terms are applied first so multi-word phrases win over single-word substrings.
#[must_use]
pub fn apply_vocabulary(text: &str, custom_terms: &[String]) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut terms: Vec<String> = Vec::with_capacity(DEFAULT_VOCABULARY.len() + custom_terms.len());
    for term in custom_terms {
        let trimmed = term.trim();
        if !trimmed.is_empty()
            && !terms
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            terms.push(trimmed.to_owned());
        }
    }
    for &builtin in DEFAULT_VOCABULARY {
        if !terms
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(builtin))
        {
            terms.push(builtin.to_owned());
        }
    }
    // Apply longest terms first so `"Next.js"` or `"CI/CD"` wins before shorter words.
    terms.sort_by_key(|t| std::cmp::Reverse(t.len()));

    let mut result = text.to_owned();
    for term in &terms {
        result = replace_word_boundary_ci(&result, term);
    }
    result
}

fn replace_word_boundary_ci(input: &str, replacement: &str) -> String {
    let needle = replacement.to_ascii_lowercase();
    if needle.is_empty() || input.len() < needle.len() {
        return input.to_owned();
    }
    let lower = input.to_ascii_lowercase();
    // Only ASCII case-folding preserves byte offsets 1:1; bail safely if lengths diverge.
    if lower.len() != input.len() {
        return input.to_owned();
    }
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0_usize;
    while let Some(rel) = lower[cursor..].find(&needle) {
        let start = cursor + rel;
        let end = start + needle.len();
        let left_ok = start == 0 || !is_word_byte(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_word_byte(bytes[end]);
        if left_ok && right_ok && input.is_char_boundary(start) && input.is_char_boundary(end) {
            out.push_str(&input[cursor..start]);
            out.push_str(replacement);
            cursor = end;
        } else {
            let next = next_char_boundary(input, start);
            out.push_str(&input[cursor..next]);
            cursor = next;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

const fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn next_char_boundary(s: &str, mut idx: usize) -> usize {
    idx += 1;
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx.min(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_and_custom_vocabulary_respect_word_boundaries() {
        assert!(DEFAULT_VOCABULARY.len() >= 50);
        let out = apply_vocabulary(
            "we moved sqlite and graphql to macos with swiftui and ci/cd",
            &["FlashLauncher".to_owned()],
        );
        assert_eq!(
            out,
            "we moved SQLite and GraphQL to macOS with SwiftUI and CI/CD"
        );
        // Should not rewrite inside longer words (e.g., "go" inside "good" or "pr" inside "print").
        let partial = apply_vocabulary("good print flashlauncher api", &["FlashLauncher".into()]);
        assert_eq!(partial, "good print FlashLauncher API");
    }

    #[test]
    fn custom_term_overrides_builtin_casing() {
        let out = apply_vocabulary("using graphql today", &["Graphql".to_owned()]);
        assert_eq!(out, "using Graphql today");
    }
}
