//! Live cloud model discovery and structured connection probing for all AI providers.
//!
//! - Uses `flash_http::HttpClient` (HTTPS-only, global-address-only DNS resolver) for cloud
//!   providers and `CustomOpenAi` so SSRF to LAN/loopback/metadata hosts is impossible.
//! - Uses `flash_http::LocalHttpClient` (`LocalScope::Loopback`) for local engines.
//! - Never logs API keys, authorization headers, or raw provider response bodies.

use std::time::{Duration, Instant};

use flash_http::{HttpClient, HttpRequest, HttpTimeouts, LocalHttpClient, LocalScope, policy};
use serde_json::Value;

use crate::cli::detect_cli_provider;
use crate::client::{discover_local_models, parse_loopback_base};
use crate::sse::extract_error_message;
use crate::{AiError, AiModel, AiProviderConfig, AiProviderKind, ProviderTestResult};

const CLOUD_DISCOVER_CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const CLOUD_DISCOVER_TOTAL_TIMEOUT: Duration = Duration::from_secs(12);
const LOCAL_PROBE_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const LOCAL_PROBE_TOTAL_TIMEOUT: Duration = Duration::from_secs(4);
const ANTHROPIC_VERSION: &str = "2023-06-01";
const OPENROUTER_REFERER: &str = "https://flashlauncher.app";
const OPENROUTER_TITLE: &str = "Flash";
const MAX_OPENROUTER_MODELS: usize = 200;

/// Validates a custom OpenAI-compatible HTTPS base URL (e.g. `https://api.groq.com/openai/v1`).
///
/// Enforces `flash_http::policy::validate_url` rules: `https://` only, port 443, non-IP valid
/// public hostname, no userinfo/query/fragment. Returns `(normalized_base, host_lower)`.
pub fn parse_custom_openai_base(raw: &str) -> Result<(String, String), AiError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(AiError::InvalidEndpoint(
            "custom OpenAI base URL must not be empty".into(),
        ));
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(AiError::InvalidEndpoint(
            "custom OpenAI base URL must not contain query or fragment".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(AiError::InvalidEndpoint(
            "custom OpenAI base URL must start with https://".into(),
        ));
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host_part = authority.split(':').next().unwrap_or("");
    let host_lower = host_part.to_ascii_lowercase();
    if !policy::is_valid_hostname(&host_lower, false) {
        return Err(AiError::InvalidEndpoint(
            "custom OpenAI host must be a valid public domain name".into(),
        ));
    }
    let declared = vec![host_lower.clone()];
    policy::validate_url(trimmed, &declared)
        .map_err(|_| AiError::InvalidEndpoint("invalid custom OpenAI HTTPS URL".into()))?;
    Ok((trimmed.to_owned(), host_lower))
}

/// Appends an `OpenAI` API path suffix (e.g. `"/chat/completions"` or `"/models"`) to a validated
/// `CustomOpenAi` base URL without duplicating `/v1`.
#[must_use]
pub fn custom_openai_endpoint(base: &str, suffix: &str) -> String {
    let clean_base = base.trim_end_matches('/');
    let clean_suffix = if suffix.starts_with('/') {
        suffix.to_owned()
    } else {
        format!("/{suffix}")
    };
    if clean_base.ends_with("/v1") {
        format!("{clean_base}{clean_suffix}")
    } else {
        format!("{clean_base}/v1{clean_suffix}")
    }
}

/// Live-fetches available chat-capable models from a cloud or `CustomOpenAi` provider.
///
/// For local providers, delegates to [`discover_local_models`]. For CLI providers, returns an
/// empty list (CLI models are statically declared in the catalog).
pub fn discover_cloud_models(
    provider: AiProviderKind,
    cfg: &AiProviderConfig,
) -> Result<Vec<AiModel>, AiError> {
    if provider.is_local() {
        return discover_local_models(provider, &cfg.base_url, &cfg.flash_version);
    }
    if provider.is_cli() {
        return Ok(Vec::new());
    }

    let (http_req, host) = build_discover_request(provider, cfg)?;
    let client = HttpClient::new_with_proxy(
        &cfg.flash_version,
        HttpTimeouts {
            connect: CLOUD_DISCOVER_CONNECT_TIMEOUT,
            total: CLOUD_DISCOVER_TOTAL_TIMEOUT,
        },
        cfg.proxy_choice.clone(),
    );
    let resp = client.send(&http_req, &[host])?;
    if !(200..300).contains(&resp.status) {
        return Err(AiError::ProviderStatus {
            status: resp.status,
            message: extract_error_message(&resp.body),
        });
    }
    let val: Value = serde_json::from_slice(&resp.body)
        .map_err(|_| AiError::Protocol("invalid JSON from models endpoint".into()))?;

    let models = match provider {
        AiProviderKind::OpenAi => parse_openai_models_json(&val, AiProviderKind::OpenAi),
        AiProviderKind::CustomOpenAi => {
            parse_openai_models_json(&val, AiProviderKind::CustomOpenAi)
        }
        AiProviderKind::Anthropic => parse_anthropic_models_json(&val),
        AiProviderKind::Gemini => parse_gemini_models_json(&val),
        AiProviderKind::OpenRouter => parse_openrouter_models_json(&val),
        _ => Vec::new(),
    };
    Ok(models)
}

/// Runs a live connection / authentication / reachability check for `provider`.
///
/// Never logs API keys, headers, or raw response bodies.
#[must_use]
pub fn test_provider_connection(
    provider: AiProviderKind,
    cfg: &AiProviderConfig,
) -> ProviderTestResult {
    let started = Instant::now();
    if provider.is_cli() {
        let info = detect_cli_provider(provider);
        let latency_ms = elapsed_ms(started);
        let model_count = crate::default_model_catalog()
            .into_iter()
            .filter(|m| m.provider == provider)
            .count();
        if info.installed {
            let msg = match info.version {
                Some(v) if !v.is_empty() => format!("Ready ({v})"),
                _ => "Ready".into(),
            };
            return ProviderTestResult {
                ok: true,
                latency_ms,
                model_count,
                error_kind: "ok".into(),
                message: msg,
            };
        }
        return ProviderTestResult {
            ok: false,
            latency_ms,
            model_count: 0,
            error_kind: "config".into(),
            message: format!(
                "{} binary not found on PATH",
                provider.cli_binary_name().unwrap_or(provider.id())
            ),
        };
    }

    if provider.is_local() {
        return probe_local_provider(provider, cfg, started);
    }

    match discover_cloud_models(provider, cfg) {
        Ok(models) => ProviderTestResult {
            ok: true,
            latency_ms: elapsed_ms(started),
            model_count: models.len(),
            error_kind: "ok".into(),
            message: format!("Connected ({} models)", models.len()),
        },
        Err(err) => classify_error(err, elapsed_ms(started)),
    }
}

fn probe_local_provider(
    provider: AiProviderKind,
    cfg: &AiProviderConfig,
    started: Instant,
) -> ProviderTestResult {
    let raw_base = if cfg.base_url.trim().is_empty() {
        provider.default_base_url()
    } else {
        cfg.base_url.as_str()
    };
    let (base, endpoint) = match parse_loopback_base(raw_base) {
        Ok(pair) => pair,
        Err(e) => return classify_error(e, elapsed_ms(started)),
    };
    let path = match provider {
        AiProviderKind::Ollama => "/api/tags",
        _ => "/v1/models",
    };
    let client = LocalHttpClient::new(
        &cfg.flash_version,
        HttpTimeouts {
            connect: LOCAL_PROBE_CONNECT_TIMEOUT,
            total: LOCAL_PROBE_TOTAL_TIMEOUT,
        },
        LocalScope::Loopback,
    );
    let resp = match client.send(
        &HttpRequest {
            method: "GET".into(),
            url: format!("{base}{path}"),
            headers: Vec::new(),
            body: None,
        },
        &[endpoint],
    ) {
        Ok(r) => r,
        Err(e) => return classify_error(AiError::Http(e), elapsed_ms(started)),
    };
    let latency_ms = elapsed_ms(started);
    if !(200..300).contains(&resp.status) {
        return classify_error(
            AiError::ProviderStatus {
                status: resp.status,
                message: extract_error_message(&resp.body),
            },
            latency_ms,
        );
    }
    let model_count =
        serde_json::from_slice::<Value>(&resp.body)
            .ok()
            .map_or(0, |v| match provider {
                AiProviderKind::Ollama => v
                    .get("models")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len),
                _ => v.get("data").and_then(Value::as_array).map_or(0, Vec::len),
            });
    ProviderTestResult {
        ok: true,
        latency_ms,
        model_count,
        error_kind: "ok".into(),
        message: if model_count == 0 {
            "Running (no models loaded)".into()
        } else {
            format!("Running ({model_count} models)")
        },
    }
}

fn build_discover_request(
    provider: AiProviderKind,
    cfg: &AiProviderConfig,
) -> Result<(HttpRequest, String), AiError> {
    let trimmed_key = cfg
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if provider == AiProviderKind::CustomOpenAi {
        let (base, host) = parse_custom_openai_base(&cfg.base_url)?;
        let mut headers = Vec::new();
        if let Some(key) = trimmed_key {
            headers.push(["authorization".into(), format!("Bearer {key}")]);
        }
        return Ok((
            HttpRequest {
                method: "GET".into(),
                url: custom_openai_endpoint(&base, "/models"),
                headers,
                body: None,
            },
            host,
        ));
    }

    let key = trimmed_key.ok_or_else(|| AiError::MissingApiKey(provider.display_name()))?;
    match provider {
        AiProviderKind::OpenAi => {
            let host = provider.cloud_host().unwrap_or("api.openai.com");
            Ok((
                HttpRequest {
                    method: "GET".into(),
                    url: format!("https://{host}/v1/models"),
                    headers: vec![["authorization".into(), format!("Bearer {key}")]],
                    body: None,
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::Anthropic => {
            let host = provider.cloud_host().unwrap_or("api.anthropic.com");
            Ok((
                HttpRequest {
                    method: "GET".into(),
                    url: format!("https://{host}/v1/models"),
                    headers: vec![
                        ["x-api-key".into(), key],
                        ["anthropic-version".into(), ANTHROPIC_VERSION.into()],
                    ],
                    body: None,
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::Gemini => {
            let host = provider
                .cloud_host()
                .unwrap_or("generativelanguage.googleapis.com");
            Ok((
                HttpRequest {
                    method: "GET".into(),
                    url: format!("https://{host}/v1beta/models"),
                    headers: vec![["x-goog-api-key".into(), key]],
                    body: None,
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::OpenRouter => {
            let host = provider.cloud_host().unwrap_or("openrouter.ai");
            Ok((
                HttpRequest {
                    method: "GET".into(),
                    url: format!("https://{host}/api/v1/models"),
                    headers: vec![
                        ["authorization".into(), format!("Bearer {key}")],
                        ["http-referer".into(), OPENROUTER_REFERER.into()],
                        ["x-title".into(), OPENROUTER_TITLE.into()],
                    ],
                    body: None,
                },
                host.to_owned(),
            ))
        }
        _ => Err(AiError::InvalidRequest("expected cloud provider")),
    }
}

fn classify_error(err: AiError, latency_ms: u64) -> ProviderTestResult {
    let (error_kind, message) = match err {
        AiError::MissingApiKey(name) => ("config", format!("API key not configured for {name}")),
        AiError::InvalidEndpoint(m) => ("config", m),
        AiError::InvalidRequest(m) => ("config", m.to_owned()),
        AiError::ProviderStatus { status, message } => {
            let kind = match status {
                401 | 403 => "auth",
                429 => "quota",
                _ => "network",
            };
            let label = match status {
                401 => "Authentication failed (HTTP 401)".into(),
                403 => "Access forbidden (HTTP 403)".into(),
                429 => "Rate limit or quota exceeded (HTTP 429)".into(),
                _ if message.is_empty() => format!("Provider returned HTTP {status}"),
                _ => format!("HTTP {status}: {message}"),
            };
            (kind, label)
        }
        AiError::Http(e) => ("network", format!("Unreachable: {e}")),
        AiError::Protocol(m) => ("network", m),
    };
    ProviderTestResult {
        ok: false,
        latency_ms,
        model_count: 0,
        error_kind: error_kind.into(),
        message,
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Parses an OpenAI-compatible `/v1/models` JSON payload into chat-capable [`AiModel`] entries.
#[must_use]
pub fn parse_openai_models_json(v: &Value, provider: AiProviderKind) -> Vec<AiModel> {
    let Some(data) = v.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut rows: Vec<(i64, AiModel)> = Vec::new();
    for item in data {
        let Some(id) = item.get("id").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if id.is_empty() || is_non_chat_model(id) {
            continue;
        }
        let created = item.get("created").and_then(Value::as_i64).unwrap_or(0);
        let lower = id.to_ascii_lowercase();
        let supports_vision = infer_openai_vision(&lower);
        let supports_tools = !lower.contains("o1-mini") && !lower.contains("o1-preview");
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        rows.push((
            created,
            AiModel {
                id: id.to_owned(),
                name,
                provider,
                supports_vision,
                supports_tools,
                local_discovered: true,
            },
        ));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    rows.into_iter().map(|(_, m)| m).collect()
}

/// Parses an Anthropic `/v1/models` JSON payload into [`AiModel`] entries.
#[must_use]
pub fn parse_anthropic_models_json(v: &Value) -> Vec<AiModel> {
    let Some(data) = v.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in data {
        let Some(id) = item.get("id").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let name = item
            .get("display_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        out.push(AiModel {
            id: id.to_owned(),
            name,
            provider: AiProviderKind::Anthropic,
            supports_vision: true,
            supports_tools: true,
            local_discovered: true,
        });
    }
    out
}

/// Parses a Google Gemini `/v1beta/models` JSON payload into chat-capable [`AiModel`] entries.
#[must_use]
pub fn parse_gemini_models_json(v: &Value) -> Vec<AiModel> {
    let Some(models) = v.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in models {
        let supports_generate = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(|m| m.as_str() == Some("generateContent")));
        if !supports_generate {
            continue;
        }
        let Some(raw_name) = item.get("name").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        let id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
        if id.is_empty() || is_non_chat_model(id) {
            continue;
        }
        let name = item
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        let lower = id.to_ascii_lowercase();
        let supports_vision = lower.contains("gemini-1.5")
            || lower.contains("gemini-2")
            || lower.contains("gemini-3")
            || lower.contains("vision");
        out.push(AiModel {
            id: id.to_owned(),
            name,
            provider: AiProviderKind::Gemini,
            supports_vision,
            supports_tools: true,
            local_discovered: true,
        });
    }
    out
}

/// Parses an `OpenRouter` `/api/v1/models` JSON payload into chat-capable [`AiModel`] entries.
#[must_use]
pub fn parse_openrouter_models_json(v: &Value) -> Vec<AiModel> {
    let Some(data) = v.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in data {
        let Some(id) = item.get("id").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if id.is_empty() || is_non_chat_model(id) {
            continue;
        }
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        let supports_vision = item
            .get("architecture")
            .and_then(|a| a.get("input_modalities"))
            .and_then(Value::as_array)
            .map_or_else(
                || infer_openai_vision(&id.to_ascii_lowercase()),
                |arr| arr.iter().any(|m| m.as_str() == Some("image")),
            );
        let supports_tools = item
            .get("supported_parameters")
            .and_then(Value::as_array)
            .is_none_or(|arr| arr.iter().any(|p| p.as_str() == Some("tools")));
        out.push(AiModel {
            id: id.to_owned(),
            name,
            provider: AiProviderKind::OpenRouter,
            supports_vision,
            supports_tools,
            local_discovered: true,
        });
        if out.len() >= MAX_OPENROUTER_MODELS {
            break;
        }
    }
    out
}

fn is_non_chat_model(id: &str) -> bool {
    const BLOCKED: &[&str] = &[
        "embedding",
        "embed-",
        "whisper",
        "tts-",
        "dall-e",
        "moderation",
        "davinci",
        "babbage",
        "curie",
        "ada",
        "transcribe",
        "sora",
        "imagen",
        "veo",
        "aqa",
        "realtime",
        "audio-preview",
        "gpt-image",
    ];
    let lower = id.to_ascii_lowercase();
    BLOCKED.iter().any(|needle| lower.contains(needle))
}

fn infer_openai_vision(lower: &str) -> bool {
    lower.contains("gpt-4o")
        || lower.contains("gpt-4.1")
        || lower.contains("gpt-4.5")
        || lower.contains("gpt-5")
        || lower.contains("gpt-4-turbo")
        || lower.contains("o3")
        || lower.contains("o4")
        || lower.contains("vision")
        || lower.contains("-vl")
        || lower.contains("claude-3")
        || lower.contains("claude-4")
        || lower.contains("claude-sonnet")
        || lower.contains("claude-opus")
        || lower.contains("claude-haiku")
        || lower.contains("gemini")
        || lower.contains("llava")
        || lower.contains("pixtral")
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use serde_json::json;

    use super::*;

    #[test]
    fn custom_openai_base_validation_enforces_https_public_hosts() {
        assert_eq!(
            parse_custom_openai_base("https://api.groq.com/openai/v1/").unwrap(),
            (
                "https://api.groq.com/openai/v1".to_owned(),
                "api.groq.com".to_owned()
            )
        );
        assert_eq!(
            custom_openai_endpoint("https://api.groq.com/openai/v1", "/models"),
            "https://api.groq.com/openai/v1/models"
        );
        assert_eq!(
            custom_openai_endpoint("https://api.deepseek.com", "/chat/completions"),
            "https://api.deepseek.com/v1/chat/completions"
        );

        for bad in [
            "",
            "http://api.groq.com/openai/v1",
            "https://127.0.0.1/v1",
            "https://169.254.169.254/latest",
            "https://localhost/v1",
            "https://api.groq.com:8443/v1",
            "https://user@api.groq.com/v1",
            "https://api.groq.com/v1?x=1",
        ] {
            assert!(
                parse_custom_openai_base(bad).is_err(),
                "{bad} must be rejected"
            );
        }
    }

    #[test]
    fn parses_cloud_model_catalogs_and_filters_non_chat_entries() {
        let openai_val = json!({
            "data": [
                { "id": "text-embedding-3-large", "created": 300 },
                { "id": "whisper-1", "created": 250 },
                { "id": "gpt-4.1", "created": 200 },
                { "id": "gpt-5-mini", "created": 350 },
                { "id": "dall-e-3", "created": 100 }
            ]
        });
        let openai = parse_openai_models_json(&openai_val, AiProviderKind::OpenAi);
        assert_eq!(openai.len(), 2);
        assert_eq!(openai[0].id, "gpt-5-mini");
        assert!(openai[0].supports_vision);
        assert!(openai[0].supports_tools);
        assert_eq!(openai[1].id, "gpt-4.1");

        let anthropic_val = json!({
            "data": [
                { "id": "claude-sonnet-4-5-20250929", "display_name": "Claude Sonnet 4.5" }
            ]
        });
        let anthropic = parse_anthropic_models_json(&anthropic_val);
        assert_eq!(anthropic.len(), 1);
        assert_eq!(anthropic[0].name, "Claude Sonnet 4.5");
        assert!(anthropic[0].supports_vision);
        assert!(anthropic[0].supports_tools);

        let gemini_val = json!({
            "models": [
                {
                    "name": "models/gemini-2.5-flash",
                    "displayName": "Gemini 2.5 Flash",
                    "supportedGenerationMethods": ["generateContent", "countTokens"]
                },
                {
                    "name": "models/text-embedding-004",
                    "displayName": "Embedding",
                    "supportedGenerationMethods": ["embedContent"]
                }
            ]
        });
        let gemini = parse_gemini_models_json(&gemini_val);
        assert_eq!(gemini.len(), 1);
        assert_eq!(gemini[0].id, "gemini-2.5-flash");
        assert!(gemini[0].supports_vision);

        let openrouter_val = json!({
            "data": [
                {
                    "id": "anthropic/claude-sonnet-4.5",
                    "name": "Anthropic: Claude Sonnet 4.5",
                    "architecture": { "input_modalities": ["text", "image"] },
                    "supported_parameters": ["tools", "temperature"]
                },
                {
                    "id": "openai/text-embedding-3-small",
                    "name": "Embedding"
                }
            ]
        });
        let or_models = parse_openrouter_models_json(&openrouter_val);
        assert_eq!(or_models.len(), 1);
        assert_eq!(or_models[0].id, "anthropic/claude-sonnet-4.5");
        assert!(or_models[0].supports_vision);
        assert!(or_models[0].supports_tools);
    }

    #[test]
    fn test_provider_connection_classifies_missing_key_and_live_local_server() {
        let missing_cfg = AiProviderConfig {
            base_url: String::new(),
            api_key: None,
            flash_version: "0.3.1".into(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let res = test_provider_connection(AiProviderKind::OpenAi, &missing_cfg);
        assert!(!res.ok);
        assert_eq!(res.error_kind, "config");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0_u8; 1024];
            let _ = sock.read(&mut buf);
            let body = r#"{"models":[{"name":"llama3.2:latest"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes());
        });

        let local_cfg = AiProviderConfig {
            base_url: format!("http://{addr}"),
            api_key: None,
            flash_version: "0.3.1".into(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let local_res = test_provider_connection(AiProviderKind::Ollama, &local_cfg);
        let _ = handle.join();
        assert!(local_res.ok);
        assert_eq!(local_res.error_kind, "ok");
        assert_eq!(local_res.model_count, 1);
    }
}
