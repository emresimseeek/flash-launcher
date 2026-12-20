//! Streaming HTTP execution and local model discovery built on `flash-http`.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use flash_http::{HttpClient, HttpRequest, HttpTimeouts, LocalHttpClient, LocalScope};
use serde_json::{Value, json};

use crate::discover::{custom_openai_endpoint, parse_custom_openai_base};
use crate::sse::{extract_error_message, parse_stream_deltas};
use crate::tools::{
    ToolCallAssembler, anthropic_message_json, anthropic_tools_json, gemini_message_json,
    gemini_tools_json, ollama_message_json, openai_message_json, openai_tools_json,
};
use crate::{
    AiError, AiModel, AiProviderConfig, AiProviderKind, AiRequest, AiUsage, StreamDelta,
    StreamTurnResult,
};

const STREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const STREAM_TOTAL_TIMEOUT: Duration = Duration::from_secs(180);
const DISCOVER_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const DISCOVER_TOTAL_TIMEOUT: Duration = Duration::from_secs(4);
const ANTHROPIC_VERSION: &str = "2023-06-01";
const OPENROUTER_REFERER: &str = "https://flashlauncher.app";
const OPENROUTER_TITLE: &str = "Flash";

/// Parses a local loopback base URL (`http://127.0.0.1:11434`, `http://localhost:1234`, etc.)
/// into `(normalized_base_url, declared_endpoint)` where `declared_endpoint` is `host:port`.
pub fn parse_loopback_base(raw: &str) -> Result<(String, String), AiError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else {
        return Err(AiError::InvalidEndpoint(
            "must start with http:// or https://".into(),
        ));
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('%') {
        return Err(AiError::InvalidEndpoint("invalid host or port".into()));
    }
    let default_port: u16 = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return Err(AiError::InvalidEndpoint("invalid IPv6 host".into()));
        };
        let port = if let Some(p_str) = tail.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .map_err(|_| AiError::InvalidEndpoint("invalid port".into()))?
        } else if tail.is_empty() {
            default_port
        } else {
            return Err(AiError::InvalidEndpoint("invalid IPv6 authority".into()));
        };
        (ipv6.to_ascii_lowercase(), port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str
            .parse::<u16>()
            .map_err(|_| AiError::InvalidEndpoint("invalid port".into()))?;
        (h.to_ascii_lowercase(), port)
    } else {
        (authority.to_ascii_lowercase(), default_port)
    };

    let is_loopback = host == "localhost"
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !is_loopback {
        return Err(AiError::InvalidEndpoint(
            "local AI endpoints must target localhost or 127.0.0.1".into(),
        ));
    }
    let endpoint = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    Ok((format!("{scheme}://{endpoint}"), endpoint))
}

/// Builds the outbound `HttpRequest` for one AI completion call.
pub fn build_chat_request(
    req: &AiRequest,
    cfg: &AiProviderConfig,
) -> Result<(HttpRequest, String), AiError> {
    if req.model.trim().is_empty() {
        return Err(AiError::InvalidRequest("model must not be empty"));
    }
    if req.messages.is_empty() {
        return Err(AiError::InvalidRequest("messages must not be empty"));
    }
    if req.provider.is_cli() {
        return Err(AiError::InvalidRequest(
            "CLI provider does not use HTTP requests",
        ));
    }
    if req.provider.is_local() {
        return build_local_chat_request(req, cfg);
    }
    if req.provider == AiProviderKind::CustomOpenAi {
        return build_custom_openai_chat_request(req, cfg);
    }
    let key = cfg
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AiError::MissingApiKey(req.provider.display_name()))?
        .to_owned();
    build_cloud_chat_request(req, key)
}

fn build_custom_openai_chat_request(
    req: &AiRequest,
    cfg: &AiProviderConfig,
) -> Result<(HttpRequest, String), AiError> {
    let (base, host) = parse_custom_openai_base(&cfg.base_url)?;
    let lower = req.model.trim().to_ascii_lowercase();
    let is_reasoning = lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("gpt-5");
    let body = build_openai_body(req, is_reasoning);
    let mut headers = vec![["content-type".into(), "application/json".into()]];
    if let Some(key) = cfg
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        headers.push(["authorization".into(), format!("Bearer {key}")]);
    }
    Ok((
        HttpRequest {
            method: "POST".into(),
            url: custom_openai_endpoint(&base, "/chat/completions"),
            headers,
            body: Some(body),
        },
        host,
    ))
}

fn build_local_chat_request(
    req: &AiRequest,
    cfg: &AiProviderConfig,
) -> Result<(HttpRequest, String), AiError> {
    let raw_base = if cfg.base_url.trim().is_empty() {
        req.provider.default_base_url()
    } else {
        cfg.base_url.as_str()
    };
    let (base, endpoint) = parse_loopback_base(raw_base)?;
    let (path, body) = match req.provider {
        AiProviderKind::Ollama => ("/api/chat", build_ollama_body(req)),
        _ => ("/v1/chat/completions", build_openai_body(req, false)),
    };
    Ok((
        HttpRequest {
            method: "POST".into(),
            url: format!("{base}{path}"),
            headers: vec![["content-type".into(), "application/json".into()]],
            body: Some(body),
        },
        endpoint,
    ))
}

fn build_cloud_chat_request(
    req: &AiRequest,
    key: String,
) -> Result<(HttpRequest, String), AiError> {
    match req.provider {
        AiProviderKind::OpenAi => {
            let host = req.provider.cloud_host().unwrap_or("api.openai.com");
            let lower = req.model.trim().to_ascii_lowercase();
            let is_reasoning = lower.starts_with("o1")
                || lower.starts_with("o3")
                || lower.starts_with("o4")
                || lower.starts_with("gpt-5");
            let body = build_openai_body(req, is_reasoning);
            Ok((
                HttpRequest {
                    method: "POST".into(),
                    url: format!("https://{host}/v1/chat/completions"),
                    headers: vec![
                        ["content-type".into(), "application/json".into()],
                        ["authorization".into(), format!("Bearer {key}")],
                    ],
                    body: Some(body),
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::OpenRouter => {
            let host = req.provider.cloud_host().unwrap_or("openrouter.ai");
            let body = build_openai_body(req, false);
            Ok((
                HttpRequest {
                    method: "POST".into(),
                    url: format!("https://{host}/api/v1/chat/completions"),
                    headers: vec![
                        ["content-type".into(), "application/json".into()],
                        ["authorization".into(), format!("Bearer {key}")],
                        ["http-referer".into(), OPENROUTER_REFERER.into()],
                        ["x-title".into(), OPENROUTER_TITLE.into()],
                    ],
                    body: Some(body),
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::Anthropic => {
            let host = req.provider.cloud_host().unwrap_or("api.anthropic.com");
            let body = build_anthropic_body(req);
            Ok((
                HttpRequest {
                    method: "POST".into(),
                    url: format!("https://{host}/v1/messages"),
                    headers: vec![
                        ["content-type".into(), "application/json".into()],
                        ["x-api-key".into(), key],
                        ["anthropic-version".into(), ANTHROPIC_VERSION.into()],
                    ],
                    body: Some(body),
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::Gemini => {
            let host = req
                .provider
                .cloud_host()
                .unwrap_or("generativelanguage.googleapis.com");
            let safe_model: String = req
                .model
                .trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .collect();
            if safe_model.is_empty() {
                return Err(AiError::InvalidRequest("invalid Gemini model name"));
            }
            let body = build_gemini_body(req);
            Ok((
                HttpRequest {
                    method: "POST".into(),
                    url: format!(
                        "https://{host}/v1beta/models/{safe_model}:streamGenerateContent?alt=sse"
                    ),
                    headers: vec![
                        ["content-type".into(), "application/json".into()],
                        ["x-goog-api-key".into(), key],
                    ],
                    body: Some(body),
                },
                host.to_owned(),
            ))
        }
        AiProviderKind::CustomOpenAi
        | AiProviderKind::Ollama
        | AiProviderKind::LmStudio
        | AiProviderKind::Mlx
        | AiProviderKind::ClaudeCli
        | AiProviderKind::CodexCli
        | AiProviderKind::AgyCli => Err(AiError::InvalidRequest("expected cloud provider")),
    }
}

fn build_ollama_body(req: &AiRequest) -> Vec<u8> {
    let mut messages = Vec::new();
    if !req.system_prompt.trim().is_empty() {
        messages.push(json!({
            "role": "system",
            "content": req.system_prompt,
        }));
    }
    for m in &req.messages {
        messages.push(ollama_message_json(m));
    }
    let mut payload = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
        "options": {
            "temperature": req.temperature,
        }
    });
    if !req.tools.is_empty()
        && let Some(map) = payload.as_object_mut()
    {
        map.insert("tools".into(), openai_tools_json(&req.tools));
    }
    serde_json::to_vec(&payload).unwrap_or_default()
}

fn build_openai_body(req: &AiRequest, is_reasoning: bool) -> Vec<u8> {
    let mut messages = Vec::new();
    if !req.system_prompt.trim().is_empty() {
        messages.push(json!({
            "role": if is_reasoning { "developer" } else { "system" },
            "content": req.system_prompt,
        }));
    }
    for m in &req.messages {
        messages.push(openai_message_json(m));
    }
    let mut payload = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
    });
    if let Some(map) = payload.as_object_mut() {
        if is_reasoning {
            map.insert(
                "reasoning_effort".into(),
                json!(req.reasoning_effort.as_str()),
            );
        } else {
            map.insert("temperature".into(), json!(req.temperature));
        }
        if !req.tools.is_empty() {
            map.insert("tools".into(), openai_tools_json(&req.tools));
        }
    }
    serde_json::to_vec(&payload).unwrap_or_default()
}

fn build_anthropic_body(req: &AiRequest) -> Vec<u8> {
    let mut messages = Vec::new();
    for m in &req.messages {
        if let Some(val) = anthropic_message_json(m) {
            messages.push(val);
        }
    }
    let mut payload = json!({
        "model": req.model,
        "max_tokens": 8192,
        "stream": true,
        "temperature": req.temperature,
        "messages": messages,
    });
    if let Some(map) = payload.as_object_mut() {
        if !req.system_prompt.trim().is_empty() {
            map.insert("system".into(), json!(req.system_prompt));
        }
        if !req.tools.is_empty() {
            map.insert("tools".into(), anthropic_tools_json(&req.tools));
        }
    }
    serde_json::to_vec(&payload).unwrap_or_default()
}

fn build_gemini_body(req: &AiRequest) -> Vec<u8> {
    let mut contents = Vec::new();
    for m in &req.messages {
        if let Some(val) = gemini_message_json(m) {
            contents.push(val);
        }
    }
    let mut payload = json!({
        "contents": contents,
        "generationConfig": {
            "temperature": req.temperature,
        }
    });
    if let Some(map) = payload.as_object_mut() {
        if !req.system_prompt.trim().is_empty() {
            map.insert(
                "system_instruction".into(),
                json!({ "parts": [{ "text": req.system_prompt }] }),
            );
        }
        if !req.tools.is_empty() {
            map.insert("tools".into(), gemini_tools_json(&req.tools));
        }
    }
    serde_json::to_vec(&payload).unwrap_or_default()
}

/// Streams a chat completion from a local or cloud provider, invoking `on_text` per text delta.
///
/// Returns `Ok(true)` when finished normally, or `Ok(false)` when stopped via `cancel`.
pub fn stream_chat<F>(
    req: &AiRequest,
    cfg: &AiProviderConfig,
    cancel: &AtomicBool,
    on_text: F,
) -> Result<bool, AiError>
where
    F: FnMut(&str) -> bool,
{
    stream_chat_with_tools(req, cfg, cancel, on_text).map(|r| r.finished)
}

/// Streams a chat completion and collects any tool calls emitted by the model.
pub fn stream_chat_with_tools<F>(
    req: &AiRequest,
    cfg: &AiProviderConfig,
    cancel: &AtomicBool,
    on_text: F,
) -> Result<StreamTurnResult, AiError>
where
    F: FnMut(&str) -> bool,
{
    stream_chat_with_callbacks(req, cfg, cancel, on_text, |_| true)
}

/// Streams a chat completion with separate callbacks for output text and reasoning traces,
/// returning assembled tool calls and optional token usage.
pub fn stream_chat_with_callbacks<F, R>(
    req: &AiRequest,
    cfg: &AiProviderConfig,
    cancel: &AtomicBool,
    on_text: F,
    on_reasoning: R,
) -> Result<StreamTurnResult, AiError>
where
    F: FnMut(&str) -> bool,
    R: FnMut(&str) -> bool,
{
    stream_chat_with_callbacks_and_timeouts(
        req,
        cfg,
        HttpTimeouts {
            connect: STREAM_CONNECT_TIMEOUT,
            total: STREAM_TOTAL_TIMEOUT,
        },
        cancel,
        on_text,
        on_reasoning,
    )
}

/// Streams a chat completion using explicit connect/total timeouts (used by latency-bounded tasks
/// such as dictation cleanup).
pub fn stream_chat_with_timeouts<F>(
    req: &AiRequest,
    cfg: &AiProviderConfig,
    timeouts: HttpTimeouts,
    cancel: &AtomicBool,
    on_text: F,
) -> Result<StreamTurnResult, AiError>
where
    F: FnMut(&str) -> bool,
{
    stream_chat_with_callbacks_and_timeouts(req, cfg, timeouts, cancel, on_text, |_| true)
}

fn stream_chat_with_callbacks_and_timeouts<F, R>(
    req: &AiRequest,
    cfg: &AiProviderConfig,
    timeouts: HttpTimeouts,
    cancel: &AtomicBool,
    mut on_text: F,
    mut on_reasoning: R,
) -> Result<StreamTurnResult, AiError>
where
    F: FnMut(&str) -> bool,
    R: FnMut(&str) -> bool,
{
    if req.provider.is_cli() {
        return crate::cli::stream_cli_chat(req, cancel, on_text);
    }
    let (http_req, target) = build_chat_request(req, cfg)?;
    let mut stream_err: Option<String> = None;
    let mut got_done = false;
    let mut callback_stopped = false;
    let mut assembler = ToolCallAssembler::default();
    let mut usage = AiUsage::default();
    let provider = req.provider;
    let mut line_handler = |line: &str| -> bool {
        match parse_stream_deltas(provider, line) {
            Ok(deltas) => {
                for delta in deltas {
                    match delta {
                        StreamDelta::Text(chunk) => {
                            if !on_text(&chunk) {
                                callback_stopped = true;
                                return false;
                            }
                        }
                        StreamDelta::Reasoning(chunk) => {
                            if !on_reasoning(&chunk) {
                                callback_stopped = true;
                                return false;
                            }
                        }
                        StreamDelta::Usage(u) => {
                            usage.merge(u);
                        }
                        StreamDelta::ToolCallStart { index, id, name } => {
                            assembler.on_start(index, id, name);
                        }
                        StreamDelta::ToolCallArgumentsDelta { index, delta } => {
                            assembler.on_args_delta(index, &delta);
                        }
                        StreamDelta::ToolCallComplete {
                            id,
                            name,
                            arguments_json,
                        } => {
                            assembler.on_complete(id, name, arguments_json);
                        }
                        StreamDelta::Done => {
                            got_done = true;
                            return false;
                        }
                    }
                }
                true
            }
            Err(msg) => {
                stream_err = Some(msg);
                false
            }
        }
    };

    let summary = if provider.is_local() {
        let client = LocalHttpClient::new(&cfg.flash_version, timeouts, LocalScope::Loopback);
        client.send_lines(&http_req, &[target], cancel, &mut line_handler)?
    } else {
        let client =
            HttpClient::new_with_proxy(&cfg.flash_version, timeouts, cfg.proxy_choice.clone());
        client.send_lines(&http_req, &[target], cancel, &mut line_handler)?
    };

    if let Some(msg) = stream_err {
        return Err(AiError::Protocol(msg));
    }
    if !(200..300).contains(&summary.status) && !summary.cancelled {
        return Err(AiError::ProviderStatus {
            status: summary.status,
            message: extract_error_message(&summary.error_body),
        });
    }
    let finished = got_done || (!summary.cancelled && !callback_stopped);
    Ok(StreamTurnResult {
        finished,
        tool_calls: assembler.finish(),
        usage: usage.is_non_zero().then_some(usage),
    })
}

/// Queries a local loopback provider (Ollama `/api/tags`, LM Studio/MLX `/v1/models`) for
/// installed models. Returns an empty list cleanly if the server is not running.
pub fn discover_local_models(
    provider: AiProviderKind,
    base_url: &str,
    flash_version: &str,
) -> Result<Vec<AiModel>, AiError> {
    if !provider.is_local() {
        return Ok(Vec::new());
    }
    let raw_base = if base_url.trim().is_empty() {
        provider.default_base_url()
    } else {
        base_url
    };
    let (base, endpoint) = parse_loopback_base(raw_base)?;
    let path = match provider {
        AiProviderKind::Ollama => "/api/tags",
        AiProviderKind::LmStudio | AiProviderKind::Mlx => "/v1/models",
        _ => return Ok(Vec::new()),
    };
    let client = LocalHttpClient::new(
        flash_version,
        HttpTimeouts {
            connect: DISCOVER_CONNECT_TIMEOUT,
            total: DISCOVER_TOTAL_TIMEOUT,
        },
        LocalScope::Loopback,
    );
    let resp = client.send(
        &HttpRequest {
            method: "GET".into(),
            url: format!("{base}{path}"),
            headers: Vec::new(),
            body: None,
        },
        &[endpoint],
    )?;
    if !(200..300).contains(&resp.status) {
        return Ok(Vec::new());
    }
    let Ok(v) = serde_json::from_slice::<Value>(&resp.body) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    match provider {
        AiProviderKind::Ollama => {
            if let Some(models) = v.get("models").and_then(Value::as_array) {
                for item in models {
                    if let Some(id) = item.get("name").and_then(Value::as_str) {
                        let lower = id.to_ascii_lowercase();
                        let vision = lower.contains("vision")
                            || lower.contains("llava")
                            || lower.contains("gemma3")
                            || lower.contains("qwen2.5vl");
                        out.push(AiModel {
                            id: id.to_owned(),
                            name: format!("{id} (Ollama)"),
                            provider,
                            supports_vision: vision,
                            supports_tools: true,
                            local_discovered: true,
                        });
                    }
                }
            }
        }
        AiProviderKind::LmStudio | AiProviderKind::Mlx => {
            if let Some(data) = v.get("data").and_then(Value::as_array) {
                for item in data {
                    if let Some(id) = item.get("id").and_then(Value::as_str) {
                        let lower = id.to_ascii_lowercase();
                        let vision = lower.contains("vision") || lower.contains("vl");
                        out.push(AiModel {
                            id: id.to_owned(),
                            name: format!("{id} ({})", provider.display_name()),
                            provider,
                            supports_vision: vision,
                            supports_tools: true,
                            local_discovered: true,
                        });
                    }
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::{AiImageAttachment, AiMessageInput, AiRole, AiToolDefinition, ReasoningEffort};

    fn sample_req(provider: AiProviderKind, model: &str) -> AiRequest {
        AiRequest {
            provider,
            model: model.into(),
            system_prompt: "Be concise.".into(),
            messages: vec![AiMessageInput {
                role: AiRole::User,
                content: "Hello".into(),
                image: Some(AiImageAttachment {
                    mime_type: "image/png".into(),
                    base64_data: "iVBORw0KGgo=".into(),
                }),
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                tool_name: None,
            }],
            temperature: 0.5,
            reasoning_effort: ReasoningEffort::Medium,
            tools: vec![AiToolDefinition {
                name: "mcp__flash__flash_notes_list".into(),
                description: "List Flash notes".into(),
                input_schema: json!({ "type": "object", "properties": {} }),
            }],
        }
    }

    #[test]
    fn rejects_non_loopback_local_urls() {
        assert!(parse_loopback_base("http://127.0.0.1:11434").is_ok());
        assert!(parse_loopback_base("http://localhost:1234/").is_ok());
        assert!(parse_loopback_base("http://192.168.1.50:11434").is_err());
        assert!(parse_loopback_base("https://example.com").is_err());
    }

    #[test]
    fn builds_valid_multimodal_payloads_for_all_providers() {
        for (provider, model) in [
            (AiProviderKind::Ollama, "llama3.2-vision"),
            (AiProviderKind::LmStudio, "local-model"),
            (AiProviderKind::OpenAi, "gpt-4o-mini"),
            (AiProviderKind::Anthropic, "claude-sonnet-4-5"),
            (AiProviderKind::Gemini, "gemini-2.5-flash"),
            (AiProviderKind::OpenRouter, "openai/gpt-4o-mini"),
        ] {
            let cfg = AiProviderConfig {
                base_url: provider.default_base_url().into(),
                api_key: if provider.is_local() {
                    None
                } else {
                    Some("test-key".into())
                },
                flash_version: "0.1.7".into(),
                proxy_choice: flash_http::ProxyChoice::default(),
            };
            let (http_req, _target) = build_chat_request(&sample_req(provider, model), &cfg)
                .unwrap_or_else(|e| panic!("{provider:?}: {e}"));
            let body: Value = serde_json::from_slice(http_req.body.as_deref().unwrap_or(&[]))
                .unwrap_or(Value::Null);
            assert!(body.is_object(), "{provider:?} body should be JSON object");
        }
    }

    fn drain_http_request(stream: &mut TcpStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut raw = Vec::new();
        let mut chunk = [0_u8; 4096];
        let mut header_end = None;
        let mut content_len = 0_usize;
        while let Ok(n) = stream.read(&mut chunk) {
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
            if header_end.is_none()
                && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
            {
                header_end = Some(pos + 4);
                let headers = String::from_utf8_lossy(&raw[..pos]);
                for line in headers.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            if let Some(end) = header_end
                && raw.len().saturating_sub(end) >= content_len
            {
                break;
            }
        }
    }

    #[test]
    fn streams_ndjson_from_real_loopback_ollama_mock() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
            drain_http_request(&mut sock);
            let body = concat!(
                "{\"message\":{\"content\":\"Hello \"},\"done\":false}\n",
                "{\"message\":{\"content\":\"Flash!\"},\"done\":false}\n",
                "{\"message\":{\"content\":\"\"},\"done\":true}\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes());
            let _ = sock.flush();
            let _ = sock.shutdown(Shutdown::Write);
        });

        let req = sample_req(AiProviderKind::Ollama, "llama3.2");
        let cfg = AiProviderConfig {
            base_url: format!("http://{addr}"),
            api_key: None,
            flash_version: "0.1.7".into(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let cancel = AtomicBool::new(false);
        let mut received = String::new();
        let finished = stream_chat(&req, &cfg, &cancel, |chunk| {
            received.push_str(chunk);
            true
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let _ = handle.join();
        assert!(finished);
        assert_eq!(received, "Hello Flash!");
    }

    #[test]
    fn discovers_models_from_real_loopback_ollama_mock() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
            drain_http_request(&mut sock);
            let body = r#"{"models":[{"name":"llama3.2:latest"},{"name":"llava:7b"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes());
            let _ = sock.flush();
            let _ = sock.shutdown(Shutdown::Write);
        });

        let models =
            discover_local_models(AiProviderKind::Ollama, &format!("http://{addr}"), "0.1.7")
                .unwrap_or_else(|e| panic!("{e}"));
        let _ = handle.join();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "llama3.2:latest");
        assert!(!models[0].supports_vision);
        assert_eq!(models[1].id, "llava:7b");
        assert!(models[1].supports_vision);
        assert!(models[1].supports_tools);
    }

    #[test]
    fn custom_openai_gpt5_anthropic_8192_and_multi_image_serialization() {
        let mut req = sample_req(AiProviderKind::CustomOpenAi, "llama-3.3-70b-versatile");
        req.messages[0].images.push(AiImageAttachment {
            mime_type: "image/jpeg".into(),
            base64_data: "/9j/4AAQ".into(),
        });

        let custom_cfg = AiProviderConfig {
            base_url: "https://api.groq.com/openai/v1".into(),
            api_key: None,
            flash_version: "0.3.1".into(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let (http_req, host) = build_chat_request(&req, &custom_cfg).unwrap();
        assert_eq!(host, "api.groq.com");
        assert_eq!(
            http_req.url,
            "https://api.groq.com/openai/v1/chat/completions"
        );
        assert!(
            !http_req.headers.iter().any(|[k, _]| k == "authorization"),
            "optional key omits authorization header"
        );
        let body: Value = serde_json::from_slice(http_req.body.as_deref().unwrap()).unwrap();
        let parts = body["messages"][1]["content"].as_array().unwrap();
        assert_eq!(parts.len(), 3, "text + 2 image_url parts");

        let gpt5_req = sample_req(AiProviderKind::OpenAi, "gpt-5-mini");
        let openai_cfg = AiProviderConfig {
            base_url: String::new(),
            api_key: Some("sk-test".into()),
            flash_version: "0.3.1".into(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let (gpt5_http, _) = build_chat_request(&gpt5_req, &openai_cfg).unwrap();
        let gpt5_body: Value = serde_json::from_slice(gpt5_http.body.as_deref().unwrap()).unwrap();
        assert_eq!(gpt5_body["reasoning_effort"], "medium");
        assert!(gpt5_body.get("temperature").is_none());
        assert_eq!(gpt5_body["messages"][0]["role"], "developer");

        let mut anth_req = sample_req(AiProviderKind::Anthropic, "claude-sonnet-4-5");
        anth_req.messages[0].images.push(AiImageAttachment {
            mime_type: "image/jpeg".into(),
            base64_data: "/9j/4AAQ".into(),
        });
        let (anth_http, _) = build_chat_request(&anth_req, &openai_cfg).unwrap();
        let anth_body: Value = serde_json::from_slice(anth_http.body.as_deref().unwrap()).unwrap();
        assert_eq!(anth_body["max_tokens"], 8192);
        assert_eq!(
            anth_body["messages"][0]["content"]
                .as_array()
                .unwrap()
                .len(),
            3
        );

        let mut gem_req = sample_req(AiProviderKind::Gemini, "gemini-2.5-flash");
        gem_req.messages[0].images.push(AiImageAttachment {
            mime_type: "image/jpeg".into(),
            base64_data: "/9j/4AAQ".into(),
        });
        let (gem_http, _) = build_chat_request(&gem_req, &openai_cfg).unwrap();
        let gem_body: Value = serde_json::from_slice(gem_http.body.as_deref().unwrap()).unwrap();
        assert_eq!(
            gem_body["contents"][0]["parts"].as_array().unwrap().len(),
            3
        );

        let mut ol_req = sample_req(AiProviderKind::Ollama, "llava:7b");
        ol_req.messages[0].images.push(AiImageAttachment {
            mime_type: "image/jpeg".into(),
            base64_data: "/9j/4AAQ".into(),
        });
        let ol_cfg = AiProviderConfig {
            base_url: "http://127.0.0.1:11434".into(),
            api_key: None,
            flash_version: "0.3.1".into(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let (ol_http, _) = build_chat_request(&ol_req, &ol_cfg).unwrap();
        let ol_body: Value = serde_json::from_slice(ol_http.body.as_deref().unwrap()).unwrap();
        assert_eq!(
            ol_body["messages"][1]["images"].as_array().unwrap().len(),
            2
        );
    }

    #[test]
    fn clean_replacement_text_strips_single_fence_and_outer_quotes() {
        use crate::clean_replacement_text;

        assert_eq!(
            clean_replacement_text("```rust\nlet x = 1;\n```"),
            "let x = 1;"
        );
        assert_eq!(
            clean_replacement_text("  ```\nHello world\n```  "),
            "Hello world"
        );
        assert_eq!(
            clean_replacement_text("\"Polished sentence.\""),
            "Polished sentence."
        );
        assert_eq!(
            clean_replacement_text("“Curly quoted reply.”"),
            "Curly quoted reply."
        );
        assert_eq!(
            clean_replacement_text("She said \"hi\" and left."),
            "She said \"hi\" and left."
        );
        let two_blocks = "```rs\na();\n```\ntext\n```rs\nb();\n```";
        assert_eq!(clean_replacement_text(two_blocks), two_blocks);
    }
}
