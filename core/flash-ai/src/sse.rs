//! Provider-specific streaming line parsers (SSE and NDJSON) and error body extraction.

use serde_json::Value;

use crate::{AiProviderKind, StreamDelta};

/// Parses one streaming line from `provider` into zero or one [`StreamDelta`].
///
/// Returns `Ok(None)` for blank lines, SSE comments, or non-text metadata frames.
/// Returns `Err(msg)` when the provider emits an explicit stream-level error object.
pub fn parse_stream_line(
    provider: AiProviderKind,
    line: &str,
) -> Result<Option<StreamDelta>, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
        return Ok(None);
    }

    match provider {
        AiProviderKind::Ollama => parse_ollama_line(trimmed),
        AiProviderKind::OpenAi
        | AiProviderKind::OpenRouter
        | AiProviderKind::LmStudio
        | AiProviderKind::Mlx => parse_openai_sse_line(trimmed),
        AiProviderKind::Anthropic => parse_anthropic_sse_line(trimmed),
        AiProviderKind::Gemini => parse_gemini_sse_line(trimmed),
    }
}

fn strip_sse_data(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("data:")?;
    let payload = rest.trim();
    if payload.is_empty() {
        None
    } else {
        Some(payload)
    }
}

fn parse_ollama_line(line: &str) -> Result<Option<StreamDelta>, String> {
    let v: Value =
        serde_json::from_str(line).map_err(|_| "invalid Ollama stream JSON".to_owned())?;
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        return Err(sanitize_error_text(err));
    }
    if let Some(content) = v
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        && !content.is_empty()
    {
        return Ok(Some(StreamDelta::Text(content.to_owned())));
    }
    if v.get("done").and_then(Value::as_bool) == Some(true) {
        return Ok(Some(StreamDelta::Done));
    }
    Ok(None)
}

fn parse_openai_sse_line(line: &str) -> Result<Option<StreamDelta>, String> {
    let Some(payload) = strip_sse_data(line) else {
        return Ok(None);
    };
    if payload == "[DONE]" {
        return Ok(Some(StreamDelta::Done));
    }
    let v: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    if let Some(msg) = extract_json_error(&v) {
        return Err(msg);
    }
    if let Some(content) = v
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        && !content.is_empty()
    {
        return Ok(Some(StreamDelta::Text(content.to_owned())));
    }
    Ok(None)
}

fn parse_anthropic_sse_line(line: &str) -> Result<Option<StreamDelta>, String> {
    let Some(payload) = strip_sse_data(line) else {
        return Ok(None);
    };
    let v: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    match v.get("type").and_then(Value::as_str) {
        Some("content_block_delta") => {
            if let Some(text) = v
                .get("delta")
                .and_then(|d| d.get("text"))
                .and_then(Value::as_str)
                && !text.is_empty()
            {
                return Ok(Some(StreamDelta::Text(text.to_owned())));
            }
            Ok(None)
        }
        Some("message_stop") => Ok(Some(StreamDelta::Done)),
        Some("error") => {
            let msg = extract_json_error(&v).unwrap_or_else(|| "Anthropic stream error".to_owned());
            Err(msg)
        }
        _ => Ok(None),
    }
}

fn parse_gemini_sse_line(line: &str) -> Result<Option<StreamDelta>, String> {
    let Some(payload) = strip_sse_data(line) else {
        return Ok(None);
    };
    let v: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    if let Some(msg) = extract_json_error(&v) {
        return Err(msg);
    }
    if let Some(parts) = v
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
    {
        let mut combined = String::new();
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                combined.push_str(text);
            }
        }
        if !combined.is_empty() {
            return Ok(Some(StreamDelta::Text(combined)));
        }
    }
    Ok(None)
}

/// Extracts a concise, sanitized error string from a non-2xx provider response body.
#[must_use]
pub fn extract_error_message(body: &[u8]) -> String {
    if let Ok(v) = serde_json::from_slice::<Value>(body)
        && let Some(msg) = extract_json_error(&v)
    {
        return msg;
    }
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        "request failed".to_owned()
    } else {
        sanitize_error_text(trimmed)
    }
}

fn extract_json_error(v: &Value) -> Option<String> {
    if let Some(err_obj) = v.get("error") {
        if let Some(msg) = err_obj.get("message").and_then(Value::as_str) {
            return Some(sanitize_error_text(msg));
        }
        if let Some(msg) = err_obj.as_str() {
            return Some(sanitize_error_text(msg));
        }
    }
    if let Some(msg) = v.get("message").and_then(Value::as_str)
        && v.get("type").and_then(Value::as_str) == Some("error")
    {
        return Some(sanitize_error_text(msg));
    }
    None
}

fn sanitize_error_text(raw: &str) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(240)
        .collect();
    single_line.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_sse_chunks_and_done() {
        let line = r#"data: {"choices":[{"delta":{"content":"Hello"}}]}"#;
        assert_eq!(
            parse_stream_line(AiProviderKind::OpenAi, line),
            Ok(Some(StreamDelta::Text("Hello".into())))
        );
        assert_eq!(
            parse_stream_line(AiProviderKind::OpenAi, "data: [DONE]"),
            Ok(Some(StreamDelta::Done))
        );
        assert_eq!(
            parse_stream_line(AiProviderKind::OpenAi, ": keepalive"),
            Ok(None)
        );
    }

    #[test]
    fn parses_ollama_ndjson_chunks_and_done() {
        let chunk =
            r#"{"model":"llama3.2","message":{"role":"assistant","content":"Hi"},"done":false}"#;
        assert_eq!(
            parse_stream_line(AiProviderKind::Ollama, chunk),
            Ok(Some(StreamDelta::Text("Hi".into())))
        );
        let done =
            r#"{"model":"llama3.2","message":{"role":"assistant","content":""},"done":true}"#;
        assert_eq!(
            parse_stream_line(AiProviderKind::Ollama, done),
            Ok(Some(StreamDelta::Done))
        );
    }

    #[test]
    fn parses_anthropic_sse_text_and_stop() {
        let delta =
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"World"}}"#;
        assert_eq!(
            parse_stream_line(AiProviderKind::Anthropic, delta),
            Ok(Some(StreamDelta::Text("World".into())))
        );
        let stop = r#"data: {"type":"message_stop"}"#;
        assert_eq!(
            parse_stream_line(AiProviderKind::Anthropic, stop),
            Ok(Some(StreamDelta::Done))
        );
    }

    #[test]
    fn parses_gemini_sse_candidates() {
        let line = r#"data: {"candidates":[{"content":{"parts":[{"text":"Hola"}]}}]}"#;
        assert_eq!(
            parse_stream_line(AiProviderKind::Gemini, line),
            Ok(Some(StreamDelta::Text("Hola".into())))
        );
    }

    #[test]
    fn extracts_provider_error_cleanly() {
        let body = br#"{"error":{"message":"Invalid API key provided"}}"#;
        assert_eq!(extract_error_message(body), "Invalid API key provided");
    }
}
