//! Offline Dictation technical vocabulary canonicalizer.
//!
//! Applies 220+ built-in developer, infrastructure, networking, and AI defaults plus
//! user-defined custom vocabulary terms with Unicode-safe word-boundary matching so spoken
//! technical phrases land with exact casing (e.g. `"graphql"` -> `"GraphQL"`, `"macos"` ->
//! `"macOS"`, `"sqlite"` -> `"SQLite"`, `"nginx"` -> `"Nginx"`, `"layer 1"` -> `"Layer 1"`).

/// Curated technical default vocabulary shipped with Flash Dictation.
pub const DEFAULT_VOCABULARY: &[&str] = &[
    "ACP",
    "Anthropic",
    "API",
    "APIs",
    "AppKit",
    "async",
    "await",
    "AWS",
    "Azure",
    "BGP",
    "Bluetooth",
    "Bun",
    "cache",
    "Caddy",
    "Cargo",
    "CDN",
    "ChaCha20",
    "cherry-pick",
    "CI/CD",
    "Claude",
    "CLI",
    "Cloudflare",
    "Codex",
    "CORS",
    "CoreAudio",
    "CoreML",
    "CPU",
    "CRLF",
    "Cron",
    "CSS",
    "CUDA",
    "daemon",
    "DB",
    "Deno",
    "DevOps",
    "DHCP",
    "diff",
    "DNS",
    "Docker",
    "Dockerfile",
    "E2EE",
    "ECDSA",
    "Ed25519",
    "Elasticsearch",
    "endpoint",
    "enum",
    "Envoy",
    "ESLint",
    "ETag",
    "FastAPI",
    "FFI",
    "Figma",
    "Firebase",
    "firewall",
    "Flutter",
    "GCP",
    "Gemini",
    "GGML",
    "GGUF",
    "Git",
    "GitHub",
    "GitLab",
    "Go",
    "Grafana",
    "GraphQL",
    "gRPC",
    "HAProxy",
    "Helm",
    "HMAC",
    "homebrew",
    "hotfix",
    "HTML",
    "HTTP",
    "HTTP/1.1",
    "HTTP/2",
    "HTTP/3",
    "HTTPS",
    "ICMP",
    "IDE",
    "Ingress",
    "iOS",
    "IPv4",
    "IPv6",
    "Istio",
    "JSON",
    "JSONL",
    "JWT",
    "Kafka",
    "Kaneo",
    "Keychain",
    "Kubernetes",
    "Lambda",
    "latency",
    "Layer 1",
    "Layer 2",
    "Layer 3",
    "Layer 4",
    "Layer 5",
    "Layer 6",
    "Layer 7",
    "Linux",
    "LLM",
    "LM Studio",
    "load balancer",
    "localhost",
    "loopback",
    "macOS",
    "Markdown",
    "MCP",
    "Memcached",
    "Metal",
    "middleware",
    "MLX",
    "MongoDB",
    "monorepo",
    "mTLS",
    "mutex",
    "MySQL",
    "NAT",
    "NativeAOT",
    "Next.js",
    "Nginx",
    "Node.js",
    "npm",
    "NPU",
    "OAuth",
    "OIDC",
    "Ollama",
    "OpenAI",
    "OpenAPI",
    "OpenSSL",
    "OpenTelemetry",
    "OTLP",
    "ORM",
    "Packet",
    "payload",
    "PKCE",
    "Playwright",
    "pnpm",
    "Postgres",
    "PostgreSQL",
    "PR",
    "PRs",
    "Prettier",
    "Prisma",
    "Prometheus",
    "Protobuf",
    "proxy",
    "Python",
    "QUIC",
    "RabbitMQ",
    "RAG",
    "RAM",
    "rate limit",
    "React",
    "rebase",
    "Redis",
    "regex",
    "REST",
    "reverse proxy",
    "RFC",
    "RIP",
    "rollback",
    "Rust",
    "rustls",
    "S3",
    "SaaS",
    "SDK",
    "SemVer",
    "Sentry",
    "serde",
    "SHA-256",
    "SNI",
    "Socket",
    "SQL",
    "SQLite",
    "squash",
    "SSE",
    "SSH",
    "SSL",
    "stderr",
    "stdin",
    "stdout",
    "struct",
    "subagent",
    "Supabase",
    "Swagger",
    "Swift",
    "SwiftPM",
    "SwiftUI",
    "systemd",
    "Tailscale",
    "Tailwind",
    "TCP",
    "Terraform",
    "throughput",
    "TLS",
    "tmux",
    "Tokio",
    "TOML",
    "Traefik",
    "TypeScript",
    "UDP",
    "UI",
    "Unix",
    "URI",
    "URL",
    "UTF-8",
    "UUID",
    "UX",
    "Valkey",
    "Vercel",
    "Vite",
    "VLAN",
    "VPN",
    "VPC",
    "VPS",
    "VS Code",
    "WAL",
    "WASM",
    "WebAssembly",
    "webhook",
    "WebRTC",
    "WebSocket",
    "Whisper",
    "WinUI",
    "WireGuard",
    "worktree",
    "Xcode",
    "XCTest",
    "YAML",
    "Zero-Trust",
    "zsh",
];

/// Returns `true` when `ch` counts as a word character for Unicode-safe boundary checks.
#[must_use]
pub fn is_unicode_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Returns `true` when `language` targets Turkish (`tr`, `tr-TR`, `tr_TR`).
#[must_use]
pub fn is_turkish_locale(language: &str) -> bool {
    let trimmed = language.trim();
    trimmed.eq_ignore_ascii_case("tr")
        || trimmed.get(..3).is_some_and(|prefix| {
            prefix.eq_ignore_ascii_case("tr-") || prefix.eq_ignore_ascii_case("tr_")
        })
}

/// Case-folds `s` with Turkish dotted/dotless `i` rules when `is_turkish` is `true`.
#[must_use]
pub fn turkish_fold(s: &str, is_turkish: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        push_folded_char(&mut out, ch, is_turkish);
    }
    out
}

fn push_folded_char(out: &mut String, ch: char, is_turkish: bool) {
    if is_turkish && ch == 'İ' {
        out.push('i');
    } else if is_turkish && ch == 'I' {
        out.push('ı');
    } else {
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
    }
}

/// Builds a folded string alongside the original `(start_byte, end_byte)` span of each folded char.
#[must_use]
pub(crate) fn fold_with_spans(input: &str, is_turkish: bool) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::with_capacity(input.len());
    let mut spans = Vec::with_capacity(input.len());
    for (byte_idx, ch) in input.char_indices() {
        let end_idx = byte_idx + ch.len_utf8();
        let before = folded.len();
        push_folded_char(&mut folded, ch, is_turkish);
        let added = folded.len() - before;
        let char_count = folded[before..before + added].chars().count();
        for _ in 0..char_count {
            spans.push((byte_idx, end_idx));
        }
    }
    (folded, spans)
}

/// Converts a char index in `folded` to its byte index in `folded`.
fn byte_to_char_idx(folded: &str, byte_idx: usize) -> usize {
    folded[..byte_idx].chars().count()
}

/// Returns the byte offset in `folded` of the first folded char originating at or after `orig_byte`.
#[must_use]
pub(crate) fn folded_byte_for_orig(
    folded: &str,
    spans: &[(usize, usize)],
    orig_byte: usize,
) -> usize {
    let mut byte_off = 0_usize;
    for (ch, &(orig_start, _)) in folded.chars().zip(spans.iter()) {
        if orig_start >= orig_byte {
            return byte_off;
        }
        byte_off += ch.len_utf8();
    }
    folded.len()
}

/// Replaces every Unicode word-bounded case-insensitive occurrence of `needle` with `replacement`.
#[must_use]
pub fn replace_term_span_ci(
    input: &str,
    needle: &str,
    replacement: &str,
    is_turkish: bool,
) -> String {
    // Pure-ASCII tech acronyms/terms (e.g. "API", "CLI", "SQLite") use dotted 'i' even inside
    // Turkish sentences ("api" -> "API", not "apı"), while non-ASCII terms keep Turkish folding.
    let fold_tr = is_turkish && !needle.is_ascii();
    let folded_needle = turkish_fold(needle, fold_tr);
    let needle_chars = folded_needle.chars().count();
    if input.is_empty() || needle_chars == 0 {
        return input.to_owned();
    }
    let (folded, spans) = fold_with_spans(input, fold_tr);
    if folded.len() < folded_needle.len() {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut orig_cursor = 0_usize;
    let mut search_from = 0_usize;
    while let Some(rel) = folded[search_from..].find(&folded_needle) {
        let f_start = search_from + rel;
        let f_end = f_start + folded_needle.len();
        let c_start = byte_to_char_idx(&folded, f_start);
        let c_end = c_start + needle_chars;
        if c_end > spans.len() || c_end == 0 {
            break;
        }
        let splits_expansion = (c_start > 0 && spans[c_start].0 == spans[c_start - 1].0)
            || (c_end < spans.len() && spans[c_end].0 == spans[c_end - 1].0);
        if splits_expansion {
            let next_step = folded[f_start..].chars().next().map_or(1, char::len_utf8);
            search_from = f_start + next_step;
            continue;
        }
        let orig_start = spans[c_start].0;
        let orig_end = spans[c_end - 1].1;
        let left_ok = input[..orig_start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_unicode_word_char(c));
        let right_ok = input[orig_end..]
            .chars()
            .next()
            .is_none_or(|c| !is_unicode_word_char(c));
        if left_ok && right_ok && orig_start >= orig_cursor {
            out.push_str(&input[orig_cursor..orig_start]);
            out.push_str(replacement);
            orig_cursor = orig_end;
            search_from = f_end;
            if !folded.is_char_boundary(search_from) {
                search_from = folded_byte_for_orig(&folded, &spans, orig_cursor);
            }
        } else {
            let next_step = folded[f_start..].chars().next().map_or(1, char::len_utf8);
            search_from = f_start + next_step;
        }
    }
    out.push_str(&input[orig_cursor..]);
    out
}

/// Applies built-in technical defaults and user custom vocabulary to `text`.
///
/// User custom terms take precedence over built-in defaults when both match the same lowercase
/// form. Longest terms are applied first so multi-word phrases win over single-word substrings.
#[must_use]
pub fn apply_vocabulary(text: &str, custom_terms: &[String]) -> String {
    apply_vocabulary_with_locale(text, custom_terms, "")
}

/// Locale-aware variant of [`apply_vocabulary`] supporting Unicode/Turkish case-folding.
#[must_use]
pub fn apply_vocabulary_with_locale(text: &str, custom_terms: &[String], language: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let is_tr = is_turkish_locale(language);
    let mut terms: Vec<String> = Vec::with_capacity(DEFAULT_VOCABULARY.len() + custom_terms.len());
    for term in custom_terms {
        let trimmed = term.trim();
        if !trimmed.is_empty() {
            let key = turkish_fold(trimmed, is_tr && !trimmed.is_ascii());
            if !terms
                .iter()
                .any(|existing| turkish_fold(existing, is_tr && !existing.is_ascii()) == key)
            {
                terms.push(trimmed.to_owned());
            }
        }
    }
    for &builtin in DEFAULT_VOCABULARY {
        let key = turkish_fold(builtin, is_tr && !builtin.is_ascii());
        if !terms
            .iter()
            .any(|existing| turkish_fold(existing, is_tr && !existing.is_ascii()) == key)
        {
            terms.push(builtin.to_owned());
        }
    }
    // Apply longest terms first so `"reverse proxy"` or `"CI/CD"` wins before shorter words.
    terms.sort_by_key(|t| std::cmp::Reverse(t.chars().count()));

    let mut result = text.to_owned();
    for term in &terms {
        result = replace_term_span_ci(&result, term, term, is_tr);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_and_custom_vocabulary_respect_word_boundaries() {
        assert!(DEFAULT_VOCABULARY.len() >= 180);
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

    #[test]
    fn unicode_and_turkish_boundaries_preserve_diacritics() {
        let out = apply_vocabulary_with_locale(
            "İstanbul tarafında nginx ve tailscale çalışıyor, özet api hazır",
            &[],
            "tr-TR",
        );
        assert_eq!(
            out,
            "İstanbul tarafında Nginx ve Tailscale çalışıyor, özet API hazır"
        );
    }
}
