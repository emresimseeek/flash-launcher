//! Provider-specific streaming line parsers (SSE and NDJSON) and error body extraction.

use serde_json::Value;

use crate::{AiProviderKind, AiUsage, StreamDelta};

/// Parses one streaming line from `provider` into zero or one [`StreamDelta`].
///
/// Returns `Ok(None)` for blank lines, SSE comments, or non-text metadata frames.
/// Returns `Err(msg)` when the provider emits an explicit stream-level error object.
pub fn parse_stream_line(
    provider: AiProviderKind,
    line: &str,
) -> Result<Option<StreamDelta>, String> {
    Ok(parse_stream_deltas(provider, line)?.into_iter().next())
}

/// Parses one streaming line from `provider` into zero or more [`StreamDelta`] events (including
/// text chunks, tool call start/delta/complete events, and `Done`).
pub fn parse_stream_deltas(
    provider: AiProviderKind,
    line: &str,
) -> Result<Vec<StreamDelta>, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
        return Ok(Vec::new());
    }

    match provider {
        AiProviderKind::Ollama => parse_ollama_line(trimmed),
        AiProviderKind::OpenAi
        | AiProviderKind::OpenRouter
        | AiProviderKind::CustomOpenAi
        | AiProviderKind::LmStudio
        | AiProviderKind::Mlx => parse_openai_sse_line(trimmed),
        AiProviderKind::Anthropic => parse_anthropic_sse_line(trimmed),
        AiProviderKind::Gemini => parse_gemini_sse_line(trimmed),
        AiProviderKind::ClaudeCli | AiProviderKind::CodexCli | AiProviderKind::AgyCli => {
            Ok(Vec::new())
        }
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

fn parse_ollama_line(line: &str) -> Result<Vec<StreamDelta>, String> {
    let v: Value =
        serde_json::from_str(line).map_err(|_| "invalid Ollama stream JSON".to_owned())?;
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        return Err(sanitize_error_text(err));
    }
    let mut out = Vec::new();
    if let Some(msg) = v.get("message") {
        if let Some(thinking) = msg.get("thinking").and_then(Value::as_str)
            && !thinking.is_empty()
        {
            out.push(StreamDelta::Reasoning(thinking.to_owned()));
        }
        if let Some(content) = msg.get("content").and_then(Value::as_str)
            && !content.is_empty()
        {
            out.push(StreamDelta::Text(content.to_owned()));
        }
        if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
            for tc in calls {
                if let Some(func) = tc.get("function")
                    && let Some(name) = func.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    let args = func.get("arguments").map_or_else(
                        || "{}".to_owned(),
                        |a| {
                            if let Some(s) = a.as_str() {
                                s.to_owned()
                            } else {
                                serde_json::to_string(a).unwrap_or_else(|_| "{}".to_owned())
                            }
                        },
                    );
                    let id = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    out.push(StreamDelta::ToolCallComplete {
                        id,
                        name: name.to_owned(),
                        arguments_json: args,
                    });
                }
            }
        }
    }
    if v.get("done").and_then(Value::as_bool) == Some(true) {
        let usage = AiUsage {
            input_tokens: v
                .get("prompt_eval_count")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            output_tokens: v.get("eval_count").and_then(Value::as_u64).unwrap_or(0),
        };
        if usage.is_non_zero() {
            out.push(StreamDelta::Usage(usage));
        }
        out.push(StreamDelta::Done);
    }
    Ok(out)
}

fn parse_openai_sse_line(line: &str) -> Result<Vec<StreamDelta>, String> {
    let Some(payload) = strip_sse_data(line) else {
        return Ok(Vec::new());
    };
    if payload == "[DONE]" {
        return Ok(vec![StreamDelta::Done]);
    }
    let v: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(Vec::new()),
    };
    if let Some(msg) = extract_json_error(&v) {
        return Err(msg);
    }
    let mut out = Vec::new();
    if let Some(usage_obj) = v.get("usage") {
        let usage = AiUsage {
            input_tokens: usage_obj
                .get("prompt_tokens")
                .and_then(Value::as_u64)
                .or_else(|| usage_obj.get("input_tokens").and_then(Value::as_u64))
                .unwrap_or(0),
            output_tokens: usage_obj
                .get("completion_tokens")
                .and_then(Value::as_u64)
                .or_else(|| usage_obj.get("output_tokens").and_then(Value::as_u64))
                .unwrap_or(0),
        };
        if usage.is_non_zero() {
            out.push(StreamDelta::Usage(usage));
        }
    }
    let Some(delta) = v
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("delta"))
    else {
        return Ok(out);
    };
    if let Some(reasoning) = delta
        .get("reasoning_content")
        .and_then(Value::as_str)
        .or_else(|| delta.get("reasoning").and_then(Value::as_str))
        && !reasoning.is_empty()
    {
        out.push(StreamDelta::Reasoning(reasoning.to_owned()));
    }
    if let Some(content) = delta.get("content").and_then(Value::as_str)
        && !content.is_empty()
    {
        out.push(StreamDelta::Text(content.to_owned()));
    }
    if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
        for (fallback_idx, tc) in tool_calls.iter().enumerate() {
            let idx = tc
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(fallback_idx);
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let func = tc.get("function");
            let name = func
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if !id.is_empty() || !name.is_empty() {
                out.push(StreamDelta::ToolCallStart {
                    index: idx,
                    id,
                    name,
                });
            }
            if let Some(args_delta) = func
                .and_then(|f| f.get("arguments"))
                .and_then(Value::as_str)
                && !args_delta.is_empty()
            {
                out.push(StreamDelta::ToolCallArgumentsDelta {
                    index: idx,
                    delta: args_delta.to_owned(),
                });
            }
        }
    }
    Ok(out)
}

fn extract_anthropic_usage(usage_obj: Option<&Value>) -> Vec<StreamDelta> {
    let Some(obj) = usage_obj else {
        return Vec::new();
    };
    let usage = AiUsage {
        input_tokens: obj.get("input_tokens").and_then(Value::as_u64).unwrap_or(0),
        output_tokens: obj
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    };
    if usage.is_non_zero() {
        vec![StreamDelta::Usage(usage)]
    } else {
        Vec::new()
    }
}

fn parse_anthropic_sse_line(line: &str) -> Result<Vec<StreamDelta>, String> {
    let Some(payload) = strip_sse_data(line) else {
        return Ok(Vec::new());
    };
    let v: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(Vec::new()),
    };
    match v.get("type").and_then(Value::as_str) {
        Some("message_start") => Ok(extract_anthropic_usage(
            v.get("message").and_then(|m| m.get("usage")),
        )),
        Some("message_delta") => Ok(extract_anthropic_usage(v.get("usage"))),
        Some("content_block_start") => {
            let idx = v
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0);
            if let Some(cb) = v.get("content_block")
                && cb.get("type").and_then(Value::as_str) == Some("tool_use")
            {
                let id = cb
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let name = cb
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                return Ok(vec![StreamDelta::ToolCallStart {
                    index: idx,
                    id,
                    name,
                }]);
            }
            Ok(Vec::new())
        }
        Some("content_block_delta") => {
            let idx = v
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0);
            if let Some(delta) = v.get("delta") {
                if let Some(thinking) = delta.get("thinking").and_then(Value::as_str)
                    && !thinking.is_empty()
                {
                    return Ok(vec![StreamDelta::Reasoning(thinking.to_owned())]);
                }
                if let Some(text) = delta.get("text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    return Ok(vec![StreamDelta::Text(text.to_owned())]);
                }
                if let Some(partial) = delta.get("partial_json").and_then(Value::as_str)
                    && !partial.is_empty()
                {
                    return Ok(vec![StreamDelta::ToolCallArgumentsDelta {
                        index: idx,
                        delta: partial.to_owned(),
                    }]);
                }
            }
            Ok(Vec::new())
        }
        Some("message_stop") => Ok(vec![StreamDelta::Done]),
        Some("error") => {
            let msg = extract_json_error(&v).unwrap_or_else(|| "Anthropic stream error".to_owned());
            Err(msg)
        }
        _ => Ok(Vec::new()),
    }
}

fn parse_gemini_sse_line(line: &str) -> Result<Vec<StreamDelta>, String> {
    let Some(payload) = strip_sse_data(line) else {
        return Ok(Vec::new());
    };
    let v: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(Vec::new()),
    };
    if let Some(msg) = extract_json_error(&v) {
        return Err(msg);
    }
    let mut out = Vec::new();
    if let Some(parts) = v
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
    {
        let mut combined_text = String::new();
        let mut combined_reasoning = String::new();
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if part.get("thought").and_then(Value::as_bool) == Some(true) {
                    combined_reasoning.push_str(text);
                } else {
                    combined_text.push_str(text);
                }
            }
            if let Some(fc) = part.get("functionCall")
                && let Some(name) = fc.get("name").and_then(Value::as_str)
                && !name.is_empty()
            {
                let args_json = fc.get("args").map_or_else(
                    || "{}".to_owned(),
                    |a| serde_json::to_string(a).unwrap_or_else(|_| "{}".to_owned()),
                );
                out.push(StreamDelta::ToolCallComplete {
                    id: String::new(),
                    name: name.to_owned(),
                    arguments_json: args_json,
                });
            }
        }
        if !combined_text.is_empty() {
            out.insert(0, StreamDelta::Text(combined_text));
        }
        if !combined_reasoning.is_empty() {
            out.insert(0, StreamDelta::Reasoning(combined_reasoning));
        }
    }
    if let Some(meta) = v.get("usageMetadata") {
        let usage = AiUsage {
            input_tokens: meta
                .get("promptTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            output_tokens: meta
                .get("candidatesTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        };
        if usage.is_non_zero() {
            out.push(StreamDelta::Usage(usage));
        }
    }
    Ok(out)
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

    #[test]
    fn parses_tool_call_deltas_across_all_four_wire_protocols() {
        // OpenAI
        let oa1 = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"mcp__flash__notes","arguments":"{\"limit\":"}}]}}]}"#;
        let oa_deltas = parse_stream_deltas(AiProviderKind::OpenAi, oa1).unwrap_or_default();
        assert_eq!(oa_deltas.len(), 2);
        assert!(matches!(
            oa_deltas[0],
            StreamDelta::ToolCallStart { index: 0, .. }
        ));
        assert!(matches!(
            oa_deltas[1],
            StreamDelta::ToolCallArgumentsDelta { index: 0, .. }
        ));

        // Ollama
        let ollama_line = r#"{"message":{"role":"assistant","content":"","tool_calls":[{"function":{"name":"mcp__flash__notes","arguments":{"limit":5}}}]},"done":false}"#;
        let ollama_deltas =
            parse_stream_deltas(AiProviderKind::Ollama, ollama_line).unwrap_or_default();
        assert_eq!(ollama_deltas.len(), 1);
        assert!(matches!(
            ollama_deltas[0],
            StreamDelta::ToolCallComplete { .. }
        ));

        // Anthropic
        let an1 = r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"mcp__flash__notes"}}"#;
        let an2 = r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"q\":\"hi\"}"}}"#;
        assert!(matches!(
            parse_stream_deltas(AiProviderKind::Anthropic, an1)
                .unwrap_or_default()
                .first(),
            Some(StreamDelta::ToolCallStart { index: 1, .. })
        ));
        assert!(matches!(
            parse_stream_deltas(AiProviderKind::Anthropic, an2)
                .unwrap_or_default()
                .first(),
            Some(StreamDelta::ToolCallArgumentsDelta { index: 1, .. })
        ));

        // Gemini
        let gm = r#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"name":"mcp__flash__notes","args":{"limit":3}}}]}}]}"#;
        assert!(matches!(
            parse_stream_deltas(AiProviderKind::Gemini, gm)
                .unwrap_or_default()
                .first(),
            Some(StreamDelta::ToolCallComplete { .. })
        ));
    }

    #[test]
    fn parses_reasoning_and_usage_across_all_four_wire_protocols() {
        // OpenAI reasoning + usage
        let oa = r#"data: {"choices":[{"delta":{"reasoning_content":"step 1"}}],"usage":{"prompt_tokens":42,"completion_tokens":18}}"#;
        let oa_d = parse_stream_deltas(AiProviderKind::OpenAi, oa).unwrap_or_default();
        assert_eq!(
            oa_d,
            vec![
                StreamDelta::Usage(AiUsage {
                    input_tokens: 42,
                    output_tokens: 18
                }),
                StreamDelta::Reasoning("step 1".into()),
            ]
        );

        // Ollama thinking + eval counts
        let ol = r#"{"message":{"role":"assistant","thinking":"plan","content":""},"done":true,"prompt_eval_count":100,"eval_count":25}"#;
        let ollama_deltas = parse_stream_deltas(AiProviderKind::Ollama, ol).unwrap_or_default();
        assert_eq!(
            ollama_deltas,
            vec![
                StreamDelta::Reasoning("plan".into()),
                StreamDelta::Usage(AiUsage {
                    input_tokens: 100,
                    output_tokens: 25
                }),
                StreamDelta::Done,
            ]
        );

        // Anthropic thinking + split usage
        let an_start = r#"data: {"type":"message_start","message":{"usage":{"input_tokens":77,"output_tokens":0}}}"#;
        let an_think = r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"deep thought"}}"#;
        let an_delta = r#"data: {"type":"message_delta","usage":{"output_tokens":33}}"#;
        assert_eq!(
            parse_stream_deltas(AiProviderKind::Anthropic, an_start).unwrap_or_default(),
            vec![StreamDelta::Usage(AiUsage {
                input_tokens: 77,
                output_tokens: 0
            })]
        );
        assert_eq!(
            parse_stream_deltas(AiProviderKind::Anthropic, an_think).unwrap_or_default(),
            vec![StreamDelta::Reasoning("deep thought".into())]
        );
        assert_eq!(
            parse_stream_deltas(AiProviderKind::Anthropic, an_delta).unwrap_or_default(),
            vec![StreamDelta::Usage(AiUsage {
                input_tokens: 0,
                output_tokens: 33
            })]
        );

        // Gemini thought part + usageMetadata
        let gm = r#"data: {"candidates":[{"content":{"parts":[{"thought":true,"text":"checking"},{"text":"answer"}]}}],"usageMetadata":{"promptTokenCount":55,"candidatesTokenCount":12}}"#;
        let gm_d = parse_stream_deltas(AiProviderKind::Gemini, gm).unwrap_or_default();
        assert_eq!(
            gm_d,
            vec![
                StreamDelta::Reasoning("checking".into()),
                StreamDelta::Text("answer".into()),
                StreamDelta::Usage(AiUsage {
                    input_tokens: 55,
                    output_tokens: 12
                }),
            ]
        );

        // OpenAI-compatible null primary fields must fall through to alternate field names.
        let oa_null = r#"data: {"choices":[{"delta":{"reasoning_content":null,"reasoning":"step 1","content":"ok"}}],"usage":{"prompt_tokens":null,"input_tokens":19,"completion_tokens":null,"output_tokens":7}}"#;
        let oa_null_d = parse_stream_deltas(AiProviderKind::OpenAi, oa_null).unwrap_or_default();
        assert_eq!(
            oa_null_d,
            vec![
                StreamDelta::Usage(AiUsage {
                    input_tokens: 19,
                    output_tokens: 7
                }),
                StreamDelta::Reasoning("step 1".into()),
                StreamDelta::Text("ok".into()),
            ]
        );
    }
}
