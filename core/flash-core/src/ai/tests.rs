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
    assert_eq!(cmds.len(), 8);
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
        notes: vec![("Daily".into(), "Ship v0.2.0".into())],
        calendar_events: vec!["10:00 Design sync".into()],
        files: vec!["/Users/demo/README.md".into()],
        has_screen_image: false,
        browser_tab: None,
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
