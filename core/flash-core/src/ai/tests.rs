use std::collections::HashMap;
use std::io::Write;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::commands::{builtin_ai_commands, render_command_prompt};
use super::context::{AiContextInputs, assemble_context, compose_system_prompt};
use super::{AiService, AiSettings};
use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::test_support::http::read_http_request;

#[derive(Default)]
struct MemoryHost {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
}

impl HostServices for MemoryHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key).cloned() {
            Some(bytes) => SecretReadResult::Found(bytes),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Ok(String::new())
    }
}

#[test]
fn builtins_exist_and_render_placeholders_with_clipboard_fallback() {
    let cmds = builtin_ai_commands();
    assert_eq!(cmds.len(), 9);
    assert!(
        cmds.iter()
            .any(|c| c.id == "builtin.make_concise" && c.slug == "concise")
    );
    let rendered = render_command_prompt("Fix: {selection}", "", "hello wrld", "");
    assert_eq!(rendered, "Fix: hello wrld");
    let translated = render_command_prompt("To {argument}: {selection}", "merhaba", "", "English");
    assert_eq!(translated, "To English: merhaba");
}

#[test]
fn context_assembly_detects_mentions_and_composes_profile_and_memories() {
    let inputs = AiContextInputs {
        clipboard: "clip text".into(),
        selection: "selected code".into(),
        front_app: "Xcode".into(),
        window_title: "main.rs — Flash".into(),
        notes: vec![("Daily".into(), "Ship v0.2.0".into())],
        calendar_events: vec!["2026-12-15 10:00–11:00: Design sync".into()],
        files: vec!["/Users/demo/README.md".into()],
        has_screen_image: false,
    };
    let res = assemble_context(
        "Summarize @clipboard and @notes and check @screen",
        &[],
        &inputs,
    );
    assert_eq!(res.tags, vec!["@clipboard", "@notes", "@screen"]);
    assert!(res.wants_screen);
    assert!(res.preamble.contains("[Clipboard]"));
    assert!(res.preamble.contains("[Flash Notes]"));
    assert!(!res.preamble.contains("[Upcoming Calendar Events]"));

    let sys = compose_system_prompt(
        "",
        "Rust developer",
        true,
        &["Prefers concise answers".into()],
    );
    assert!(sys.contains("Rust developer"));
    assert!(sys.contains("Prefers concise answers"));
}

#[test]
fn byok_keys_store_in_host_services_and_never_leak_in_state_json() {
    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.2.0".into());
    let host = Arc::new(MemoryHost::default());
    {
        let mut g = svc.inner.lock().unwrap();
        g.host = Some(host);
    }

    let secret = "sk-super-secret-value-12345";
    let res = svc
        .handle_command_json(
            &json!({"op":"set_api_key","provider":"openai","api_key":secret}).to_string(),
            &AiContextInputs::default(),
        )
        .unwrap();
    assert!(res.contains("\"has_key\":true"));

    let state = svc.state_json().unwrap();
    assert!(
        !state.contains(secret),
        "raw API key must never appear in state JSON"
    );
    let v: Value = serde_json::from_str(&state).unwrap();
    let openai = v["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "openai")
        .unwrap();
    assert_eq!(openai["has_key"], true);

    let del = svc
        .handle_command_json(
            &json!({"op":"delete_api_key","provider":"openai"}).to_string(),
            &AiContextInputs::default(),
        )
        .unwrap();
    assert!(del.contains("\"has_key\":false"));
}

#[test]
fn custom_commands_chats_and_memories_round_trip() {
    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.2.0".into());
    let ctx = AiContextInputs::default();

    let saved: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"command_save","title":"Commit Msg","prompt":"Write commit for {selection}"})
                .to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let cmd_id = saved["command"]["id"].as_str().unwrap().to_owned();
    let exported = svc
        .handle_command_json(&json!({"op":"command_export"}).to_string(), &ctx)
        .unwrap();
    assert!(exported.contains("Commit Msg"));

    svc.handle_command_json(
        &json!({"op":"command_delete","id":cmd_id}).to_string(),
        &ctx,
    )
    .unwrap();
    let imported: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"command_import","json":exported}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(imported["imported"], 1);

    let created: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"chat_create","title":"Refactor"}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let chat_id = created["chat"]["id"].as_str().unwrap().to_owned();
    svc.handle_command_json(
        &json!({"op":"chat_pin","id":chat_id,"pinned":true}).to_string(),
        &ctx,
    )
    .unwrap();
    let list: Value = serde_json::from_str(
        &svc.handle_command_json(&json!({"op":"chat_list","query":"refac"}).to_string(), &ctx)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(list["chats"].as_array().unwrap().len(), 1);
    assert_eq!(list["chats"][0]["pinned"], true);

    let mem: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"memory_add","content":"Uses SwiftUI and Rust"}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let mem_id = mem["memory"]["id"].as_str().unwrap().to_owned();
    svc.handle_command_json(&json!({"op":"memory_delete","id":mem_id}).to_string(), &ctx)
        .unwrap();
}

#[test]
fn streams_live_quick_ai_from_local_loopback_server_and_records_history() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let _ = read_http_request(&mut sock);
        let body = concat!(
            "{\"message\":{\"content\":\"Local \"},\"done\":false}\n",
            "{\"message\":{\"content\":\"AI works\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"\"},\"done\":true}\n"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.2.0".into());
    {
        let mut g = svc.inner.lock().unwrap();
        g.settings = AiSettings {
            ollama_url: format!("http://{addr}"),
            ..AiSettings::default()
        };
    }

    let started: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"ask","prompt":"Say hi"}).to_string(),
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(started["status"], "streaming");

    let mut done_text = String::new();
    for _ in 0..100 {
        let snap: Value = serde_json::from_str(
            &svc.handle_command_json(
                &json!({"op":"stream_snapshot"}).to_string(),
                &AiContextInputs::default(),
            )
            .unwrap(),
        )
        .unwrap();
        if snap["status"] == "done" {
            done_text = snap["text"].as_str().unwrap().to_owned();
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let _ = server.join();
    assert_eq!(done_text, "Local AI works");

    let hist: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"quick_history_list"}).to_string(),
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(hist["history"][0]["response"], "Local AI works");
}

#[test]
fn cli_providers_are_exposed_in_state_and_reject_api_key_writes() {
    use flash_ai::AiProviderKind;

    assert_eq!(
        AiProviderKind::parse("claude"),
        Some(AiProviderKind::Anthropic)
    );
    assert_eq!(
        AiProviderKind::parse("claude_cli"),
        Some(AiProviderKind::ClaudeCli)
    );
    assert_eq!(
        AiProviderKind::parse("codex_cli"),
        Some(AiProviderKind::CodexCli)
    );
    assert_eq!(
        AiProviderKind::parse("agy_cli"),
        Some(AiProviderKind::AgyCli)
    );
    assert!(!AiProviderKind::ClaudeCli.requires_api_key());
    assert!(!AiProviderKind::CodexCli.requires_api_key());
    assert!(!AiProviderKind::AgyCli.requires_api_key());
    assert!(!AiProviderKind::Ollama.requires_api_key());
    assert!(AiProviderKind::Anthropic.requires_api_key());

    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.3.1".into());
    let state: Value = serde_json::from_str(&svc.state_json().unwrap()).unwrap();
    let providers = state["providers"].as_array().unwrap();

    for cli_id in ["claude_cli", "codex_cli", "agy_cli"] {
        let entry = providers
            .iter()
            .find(|p| p["id"] == cli_id)
            .unwrap_or_else(|| panic!("missing CLI provider {cli_id}"));
        assert_eq!(entry["is_cli"], true);
        assert_eq!(entry["is_local"], false);
        assert_eq!(entry["has_key"], true);
        assert!(entry["cli_installed"].is_boolean());
    }

    let models = state["models"].as_array().unwrap();
    for m_id in ["default", "sonnet", "opus", "haiku"] {
        assert!(
            models
                .iter()
                .any(|m| m["provider"] == "claude_cli" && m["id"] == m_id),
            "missing claude_cli model {m_id}"
        );
    }
    assert!(
        models
            .iter()
            .any(|m| m["provider"] == "codex_cli" && m["id"] == "default")
    );
    assert!(
        models
            .iter()
            .any(|m| m["provider"] == "agy_cli" && m["id"] == "default")
    );

    let err = svc.handle_command_json(
        &json!({"op":"set_api_key","provider":"claude_cli","api_key":"sk-nope"}).to_string(),
        &AiContextInputs::default(),
    );
    assert!(err.is_err());
}

#[expect(
    clippy::too_many_lines,
    reason = "sets up two synchronized mock HTTP servers to verify concurrent stream isolation"
)]
#[test]
fn concurrent_quick_and_chat_streams_do_not_cancel_each_other() {
    use std::sync::Barrier;

    let gate = Arc::new(Barrier::new(2));
    let l1 = TcpListener::bind("127.0.0.1:0").unwrap();
    let a1 = l1.local_addr().unwrap();
    let l2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let a2 = l2.local_addr().unwrap();

    let g1 = Arc::clone(&gate);
    let t1 = thread::spawn(move || {
        let (mut sock, _) = l1.accept().unwrap();
        let _ = read_http_request(&mut sock);
        g1.wait();
        let body = "{\"message\":{\"content\":\"Chat reply\"},\"done\":false}\n{\"message\":{\"content\":\"\"},\"done\":true}\n";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    let g2 = Arc::clone(&gate);
    let t2 = thread::spawn(move || {
        let (mut sock, _) = l2.accept().unwrap();
        let _ = read_http_request(&mut sock);
        g2.wait();
        let body =
            "data: {\"choices\":[{\"delta\":{\"content\":\"Quick reply\"}}]}\n\ndata: [DONE]\n\n";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.3.2".into());
    svc.set_test_settings(AiSettings {
        ollama_url: format!("http://{a1}"),
        lmstudio_url: format!("http://{a2}"),
        ..AiSettings::default()
    });

    let chat_snap: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"chat_send","prompt":"Hello chat","provider":"ollama","model":"llama3.2"})
                .to_string(),
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    let s1 = chat_snap["stream_id"].as_u64().unwrap();

    let quick_snap: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"ask","prompt":"Hello quick","provider":"lmstudio","model":"local-model"})
                .to_string(),
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    let s2 = quick_snap["stream_id"].as_u64().unwrap();
    assert_ne!(s1, s2);

    let mut d1 = String::new();
    let mut d2 = String::new();
    for _ in 0..100 {
        let v1: Value = serde_json::from_str(
            &svc.handle_command_json(
                &json!({"op":"stream_snapshot","stream_id":s1}).to_string(),
                &AiContextInputs::default(),
            )
            .unwrap(),
        )
        .unwrap();
        let v2: Value = serde_json::from_str(
            &svc.handle_command_json(
                &json!({"op":"stream_snapshot","stream_id":s2}).to_string(),
                &AiContextInputs::default(),
            )
            .unwrap(),
        )
        .unwrap();
        if v1["status"] == "done" {
            d1 = v1["text"].as_str().unwrap().to_owned();
        }
        if v2["status"] == "done" {
            d2 = v2["text"].as_str().unwrap().to_owned();
        }
        if !d1.is_empty() && !d2.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let _ = t1.join();
    let _ = t2.join();
    assert_eq!(d1, "Chat reply");
    assert_eq!(d2, "Quick reply");

    // Legacy stream_snapshot without stream_id returns latest stream (s2).
    let latest: Value = serde_json::from_str(
        &svc.handle_command_json(r#"{"op":"stream_snapshot"}"#, &AiContextInputs::default())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(latest["stream_id"].as_u64().unwrap(), s2);
}

#[test]
fn per_provider_local_discovery_merges_without_wiping_other_providers() {
    let l_ollama = TcpListener::bind("127.0.0.1:0").unwrap();
    let a_ollama = l_ollama.local_addr().unwrap();
    let t_ollama = thread::spawn(move || {
        let (mut sock, _) = l_ollama.accept().unwrap();
        let _ = read_http_request(&mut sock);
        let body = r#"{"models":[{"name":"qwen2.5:7b"}]}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    let l_lm = TcpListener::bind("127.0.0.1:0").unwrap();
    let a_lm = l_lm.local_addr().unwrap();
    let t_lm = thread::spawn(move || {
        let (mut sock, _) = l_lm.accept().unwrap();
        let _ = read_http_request(&mut sock);
        let body = r#"{"data":[{"id":"lmstudio-mistral-7b"}]}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.3.2".into());
    svc.set_test_settings(AiSettings {
        ollama_url: format!("http://{a_ollama}"),
        lmstudio_url: format!("http://{a_lm}"),
        ..AiSettings::default()
    });

    svc.handle_command_json(
        r#"{"op":"discover_local_models","provider":"ollama"}"#,
        &AiContextInputs::default(),
    )
    .unwrap();
    let after_lm: Value = serde_json::from_str(
        &svc.handle_command_json(
            r#"{"op":"discover_local_models","provider":"lmstudio"}"#,
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    let _ = t_ollama.join();
    let _ = t_lm.join();

    let models = after_lm["models"].as_array().unwrap();
    assert!(
        models
            .iter()
            .any(|m| m["provider"] == "ollama" && m["id"] == "qwen2.5:7b"),
        "LM Studio probe must not erase Ollama discovered models"
    );
    assert!(
        models
            .iter()
            .any(|m| m["provider"] == "lm_studio" && m["id"] == "lmstudio-mistral-7b"),
        "LM Studio discovered model should be present"
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "end-to-end chat send, regenerate, edit, export, readonly MCP grant, and message delete"
)]
#[test]
fn chat_regenerate_edit_delete_export_and_readonly_tools_work_end_to_end() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for reply in ["First answer", "Regenerated answer", "Edited answer"] {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut sock);
            let body = format!(
                "{{\"message\":{{\"content\":\"{reply}\"}},\"done\":false}}\n{{\"message\":{{\"content\":\"\"}},\"done\":true}}\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes());
        }
    });

    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.3.2".into());
    svc.set_test_settings(AiSettings {
        ollama_url: format!("http://{addr}"),
        ..AiSettings::default()
    });
    let ctx = AiContextInputs::default();

    let wait_done = |stream_id: u64| {
        for _ in 0..100 {
            let snap: Value = serde_json::from_str(
                &svc.handle_command_json(
                    &json!({"op":"stream_snapshot","stream_id":stream_id}).to_string(),
                    &ctx,
                )
                .unwrap(),
            )
            .unwrap();
            if snap["status"] == "done" {
                return snap["text"].as_str().unwrap().to_owned();
            }
            thread::sleep(Duration::from_millis(15));
        }
        panic!("stream {stream_id} did not finish");
    };

    let s1: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"chat_send","prompt":"Initial question","attachments":[{"kind":"file","label":"notes.rs","content":"fn main() {}"}]}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let chat_id = s1["chat_id"].as_str().unwrap().to_owned();
    assert_eq!(wait_done(s1["stream_id"].as_u64().unwrap()), "First answer");

    // Verify attachments_json round-tripped in chat_get.
    let get1: Value = serde_json::from_str(
        &svc.handle_command_json(&json!({"op":"chat_get","id":chat_id}).to_string(), &ctx)
            .unwrap(),
    )
    .unwrap();
    let msgs1 = get1["messages"].as_array().unwrap();
    assert_eq!(msgs1.len(), 2);
    assert_eq!(msgs1[0]["attachments"][0]["label"], "notes.rs");
    let user_msg_id = msgs1[0]["id"].as_str().unwrap().to_owned();

    // Regenerate replaces assistant reply.
    let s2: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"chat_regenerate","chat_id":chat_id}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        wait_done(s2["stream_id"].as_u64().unwrap()),
        "Regenerated answer"
    );

    // Edit user turn truncates old reply and re-streams.
    let s3: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"chat_edit_message","chat_id":chat_id,"message_id":user_msg_id,"content":"Updated question"}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        wait_done(s3["stream_id"].as_u64().unwrap()),
        "Edited answer"
    );
    let _ = server.join();

    // Export Markdown contains updated turn and assistant reply.
    let exported: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"chat_export","chat_id":chat_id}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let md = exported["markdown"].as_str().unwrap();
    assert!(md.contains("Updated question"));
    assert!(md.contains("Edited answer"));

    // Session read-only MCP approval toggle + delete single message.
    svc.handle_command_json(
        &json!({"op":"chat_allow_readonly_tools","chat_id":chat_id,"allow":true}).to_string(),
        &ctx,
    )
    .unwrap();
    let get2: Value = serde_json::from_str(
        &svc.handle_command_json(&json!({"op":"chat_get","id":chat_id}).to_string(), &ctx)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(get2["chat"]["readonly_tools_allowed"], true);
    let assistant_id = get2["messages"][1]["id"].as_str().unwrap().to_owned();
    svc.handle_command_json(
        &json!({"op":"chat_delete_message","chat_id":chat_id,"message_id":assistant_id})
            .to_string(),
        &ctx,
    )
    .unwrap();
    let get3: Value = serde_json::from_str(
        &svc.handle_command_json(&json!({"op":"chat_get","id":chat_id}).to_string(), &ctx)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(get3["messages"].as_array().unwrap().len(), 1);
}

#[test]
fn window_context_attachment_file_read_clean_replacement_and_smart_fallback() {
    let inputs = AiContextInputs {
        front_app: "Cursor".into(),
        window_title: "lib.rs — flash".into(),
        calendar_events: vec!["2026-12-15 10:00–11:00: Architecture Review".into()],
        ..AiContextInputs::default()
    };
    let resolved = assemble_context("Check @app and @calendar, ignore @browser", &[], &inputs);
    assert_eq!(resolved.tags, vec!["@window", "@calendar"]);
    assert!(resolved.preamble.contains("[Active Window]"));
    assert!(resolved.preamble.contains("App: Cursor"));
    assert!(resolved.preamble.contains("Title: lib.rs — flash"));
    assert!(
        resolved
            .preamble
            .contains("10:00–11:00: Architecture Review")
    );

    let clock = Arc::new(CoreClock::fixed(1_765_000_000_000));
    let svc = AiService::new(clock, "0.3.2".into());
    let host = Arc::new(MemoryHost::default());
    svc.inner.lock().unwrap().host = Some(host);

    // Custom OpenAI API key storage works via set_api_key + smart fallback picks OpenAI when keyed.
    svc.handle_command_json(
        &json!({"op":"set_api_key","provider":"openai","api_key":"sk-test-123"}).to_string(),
        &AiContextInputs::default(),
    )
    .unwrap();
    svc.handle_command_json(
        &json!({"op":"set_api_key","provider":"custom_openai","api_key":"gsk-test-456"})
            .to_string(),
        &AiContextInputs::default(),
    )
    .unwrap();
    let state: Value = serde_json::from_str(&svc.state_json().unwrap()).unwrap();
    assert_eq!(state["effective_default_provider"], "openai");

    // clean_replacement op
    let cleaned: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"clean_replacement","text":"```txt\nHello!\n```"}).to_string(),
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cleaned["text"], "Hello!");

    // read_attachment_file op
    let tmp = std::env::temp_dir().join("flash_ai_test_attachment.txt");
    std::fs::write(&tmp, "fn hello() {}\n").unwrap();
    let read_res: Value = serde_json::from_str(
        &svc.handle_command_json(
            &json!({"op":"read_attachment_file","path":tmp.to_string_lossy()}).to_string(),
            &AiContextInputs::default(),
        )
        .unwrap(),
    )
    .unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(read_res["kind"], "file");
    assert_eq!(read_res["content"], "fn hello() {}\n");
    assert_eq!(read_res["truncated"], false);
}

#[expect(
    clippy::too_many_lines,
    reason = "verifies ai_routing settings, new builtins, custom command Root Search, and global hotkeys"
)]
#[test]
fn custom_ai_commands_and_new_builtins_are_searchable_and_hotkey_bindable() {
    use crate::abi::Scope;
    use crate::action::Action;
    use crate::core::Core;
    use crate::search::SearchRequest;
    use crate::test_support::events::{Got, channel_sink};
    use crate::test_support::start::{T0, config, temp_dir_in};
    use crate::test_support::wait::wait_for;

    let dir = temp_dir_in("flash-core-ai", "custom-commands-root-search");
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let mut cfg = config(&dir, Some(sink), &clock);
    cfg.small_wins = true;
    let core = Core::new(cfg).unwrap();

    // Verify [ai_routing] settings and custom_openai provider live update with zero index shift.
    core.setting_set("ai.default_provider", "\"custom_openai\"")
        .unwrap();
    core.setting_set("ai_routing.quick_provider", "\"gemini\"")
        .unwrap();
    core.setting_set("ai_routing.quick_model", "\"gemini-2.5-flash\"")
        .unwrap();
    core.setting_set(
        "ai_routing.custom_openai_url",
        "\"https://api.groq.com/openai/v1\"",
    )
    .unwrap();
    assert!(
        core.setting_set("ai_routing.custom_openai_url", "\"http://127.0.0.1:8080\"")
            .is_err(),
        "non-HTTPS custom_openai_url must be rejected"
    );
    let ai_state: Value = serde_json::from_str(&core.ai_state_json().unwrap()).unwrap();
    assert_eq!(ai_state["default_provider"], "custom_openai");
    assert_eq!(ai_state["routing"]["quick_provider"], "gemini");
    assert_eq!(ai_state["routing"]["quick_model"], "gemini-2.5-flash");
    assert_eq!(
        ai_state["routing"]["custom_openai_url"],
        "https://api.groq.com/openai/v1"
    );

    // Verify new built-in AI commands are activatable and hotkey-bindable.
    core.hotkey_set("commands:ai.selection_palette", "alt+shift+KeyA")
        .unwrap();
    assert_eq!(
        core.hotkey_fired("alt+shift+KeyA").unwrap(),
        Action::FlashCommand("ai_selection_palette".into())
    );
    core.hotkey_set("commands:ai.make_concise", "alt+shift+KeyC")
        .unwrap();
    assert_eq!(
        core.hotkey_fired("alt+shift+KeyC").unwrap(),
        Action::FlashCommand("ai_make_concise".into())
    );

    // Save a custom AI command with slug and output_mode.
    let saved: Value = serde_json::from_str(
        &core
            .ai_command_json(
                &json!({
                    "op": "command_save",
                    "title": "SQL Optimizer",
                    "slug": "/sqlopt",
                    "output_mode": "replace",
                    "prompt": "Optimize SQL: {selection}"
                })
                .to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    let cmd_id = saved["command"]["id"].as_str().unwrap().to_owned();
    assert_eq!(saved["command"]["slug"], "sqlopt");
    assert_eq!(saved["command"]["output_mode"], "replace");

    // Search for the custom AI command in Root Search.
    let q_no = core
        .search(&SearchRequest {
            text: "sqlopt",
            scope: Scope::Root,
            limit: 10,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let expected_key = format!("commands:ai.custom.{cmd_id}");
    let got = wait_for(
        &rx,
        |ev| matches!(ev, Got::Results { query_no, .. } if *query_no == q_no),
    );
    let Got::Results { block_no, .. } = got else {
        panic!("expected search results");
    };
    let mut found_row = None;
    for row in 0..10 {
        if let Ok(key) = core.row_item_key(q_no, block_no, row)
            && key == expected_key
        {
            found_row = Some(row);
            break;
        }
    }
    assert!(
        found_row.is_some(),
        "custom AI command should appear in Root Search"
    );

    // Bind a global hotkey directly to the custom AI command and fire it.
    core.hotkey_set(&expected_key, "alt+shift+KeyS").unwrap();
    assert_eq!(
        core.hotkey_fired("alt+shift+KeyS").unwrap(),
        Action::FlashCommand(format!("ai_command:{cmd_id}"))
    );
}
