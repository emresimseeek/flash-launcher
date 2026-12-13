use std::collections::HashMap;
use std::io::{Read, Write};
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
        let mut buf = [0_u8; 4096];
        let _ = sock.read(&mut buf);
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
