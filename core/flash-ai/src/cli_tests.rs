use super::*;
use crate::{AiMessageInput, ReasoningEffort};

fn sample_cli_req(provider: AiProviderKind, model: &str) -> AiRequest {
    AiRequest {
        provider,
        model: model.into(),
        system_prompt: "Be concise.".into(),
        messages: vec![AiMessageInput {
            role: AiRole::User,
            content: "Hello agent".into(),
            image: None,
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        }],
        temperature: 0.5,
        reasoning_effort: ReasoningEffort::Medium,
        tools: Vec::new(),
    }
}

#[test]
fn builds_verified_argv_for_all_three_cli_providers() {
    let claude_args = build_cli_args(&sample_cli_req(AiProviderKind::ClaudeCli, "sonnet"));
    assert!(claude_args.contains(&"-p".to_owned()));
    assert!(claude_args.contains(&"stream-json".to_owned()));
    assert!(claude_args.contains(&"--include-partial-messages".to_owned()));
    assert!(claude_args.contains(&"--no-session-persistence".to_owned()));
    assert!(claude_args.contains(&"--tools".to_owned()));
    assert!(claude_args.contains(&"--model".to_owned()));
    assert!(claude_args.contains(&"sonnet".to_owned()));
    assert!(!claude_args.contains(&"--system-prompt".to_owned()));
    assert!(!claude_args.iter().any(|arg| arg.contains("Be concise.")));
    assert!(!claude_args.contains(&"--bare".to_owned()));

    let claude_default = build_cli_args(&sample_cli_req(AiProviderKind::ClaudeCli, "default"));
    assert!(!claude_default.contains(&"--model".to_owned()));

    let agy_args = build_cli_args(&sample_cli_req(AiProviderKind::AgyCli, "default"));
    assert_eq!(
        agy_args,
        vec![
            "--print",
            "--output-format",
            "stream-json",
            "--disable-slash-commands"
        ]
    );

    let codex_args = build_cli_args(&sample_cli_req(AiProviderKind::CodexCli, "gpt-5"));
    assert_eq!(
        codex_args,
        vec![
            "exec",
            "--json",
            "--skip-git-repo-check",
            "--model",
            "gpt-5",
            "-"
        ]
    );
}

#[test]
fn passes_system_prompt_via_stdin_never_argv_for_all_cli_providers() {
    let private_memory = "User profile: prefers Rust and local-first tools.";
    for provider in [
        AiProviderKind::ClaudeCli,
        AiProviderKind::CodexCli,
        AiProviderKind::AgyCli,
    ] {
        let mut req = sample_cli_req(provider, "default");
        req.system_prompt = format!("  {private_memory}  ");

        let args = build_cli_args(&req);
        assert!(
            !args.iter().any(|arg| arg == "--system-prompt"),
            "{provider:?} argv must not pass --system-prompt"
        );
        assert!(
            !args.iter().any(|arg| arg.contains(private_memory)),
            "{provider:?} argv must never leak system_prompt/memories to process listings"
        );
        assert!(
            !args.iter().any(|arg| arg.contains("Hello agent")),
            "{provider:?} argv must never leak user prompt to process listings"
        );

        let stdin_payload = format_cli_prompt(&req);
        assert_eq!(
            stdin_payload,
            format!("System instructions:\n{private_memory}\n\nHello agent")
        );

        let mut empty_sys = sample_cli_req(provider, "default");
        empty_sys.system_prompt = "   ".into();
        assert_eq!(format_cli_prompt(&empty_sys), "Hello agent");
    }
}

#[test]
fn parses_claude_partial_deltas_and_ignores_duplicate_assistant_frame() {
    let mut p = CliStreamParser::new(AiProviderKind::ClaudeCli);
    let l1 = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hello "}}}"#;
    let l2 = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"world!"}}}"#;
    let l3 =
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world!"}]}}"#;
    let l4 = r#"{"type":"result","is_error":false,"result":"Hello world!"}"#;

    assert_eq!(
        p.parse_line(l1),
        Ok(vec![CliLineEvent::Text("Hello ".into())])
    );
    assert_eq!(
        p.parse_line(l2),
        Ok(vec![CliLineEvent::Text("world!".into())])
    );
    assert_eq!(p.parse_line(l3), Ok(Vec::new()));
    assert_eq!(p.parse_line(l4), Ok(vec![CliLineEvent::Done]));
}

#[test]
fn parses_claude_assistant_fallback_and_error_result() {
    let mut p = CliStreamParser::new(AiProviderKind::ClaudeCli);
    let l1 =
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Fallback reply"}]}}"#;
    assert_eq!(
        p.parse_line(l1),
        Ok(vec![CliLineEvent::Text("Fallback reply".into())])
    );

    let mut p_err = CliStreamParser::new(AiProviderKind::ClaudeCli);
    let err_line = r#"{"type":"result","is_error":true,"result":"Please sign in"}"#;
    assert_eq!(p_err.parse_line(err_line), Err("Please sign in".into()));
}

#[test]
fn parses_agy_json_deltas_result_and_plain_text_fallback() {
    let mut p = CliStreamParser::new(AiProviderKind::AgyCli);
    let l1 = r#"{"delta":{"text":"Hi "}}"#;
    let l2 = r#"{"event":{"delta":{"text":"there"}}}"#;
    let l3 = r#"{"type":"result","result":"Hi there"}"#;
    assert_eq!(p.parse_line(l1), Ok(vec![CliLineEvent::Text("Hi ".into())]));
    assert_eq!(
        p.parse_line(l2),
        Ok(vec![CliLineEvent::Text("there".into())])
    );
    assert_eq!(p.parse_line(l3), Ok(vec![CliLineEvent::Done]));

    let mut p_plain = CliStreamParser::new(AiProviderKind::AgyCli);
    assert_eq!(
        p_plain.parse_line("Plain response line 1"),
        Ok(vec![CliLineEvent::Text("Plain response line 1".into())])
    );
    assert_eq!(
        p_plain.parse_line("Plain response line 2"),
        Ok(vec![CliLineEvent::Text("\nPlain response line 2".into())])
    );
}

#[test]
fn parses_codex_item_updates_completion_and_failure() {
    let mut p = CliStreamParser::new(AiProviderKind::CodexCli);
    let u1 = r#"{"type":"item.updated","item":{"id":"m1","type":"agent_message","text":"Step 1"}}"#;
    let u2 = r#"{"type":"item.completed","item":{"id":"m1","type":"agent_message","text":"Step 1 done."}}"#;
    let done = r#"{"type":"turn.completed"}"#;

    assert_eq!(
        p.parse_line(u1),
        Ok(vec![CliLineEvent::Text("Step 1".into())])
    );
    assert_eq!(
        p.parse_line(u2),
        Ok(vec![CliLineEvent::Text(" done.".into())])
    );
    assert_eq!(p.parse_line(done), Ok(vec![CliLineEvent::Done]));

    let mut p_err = CliStreamParser::new(AiProviderKind::CodexCli);
    let failed = r#"{"type":"turn.failed","error":{"message":"Auth expired"}}"#;
    assert_eq!(p_err.parse_line(failed), Err("Auth expired".into()));
}

#[test]
fn resolves_executable_binary_in_custom_dir() {
    let tmp = env::temp_dir().join(format!("flash-ai-cli-lookup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    #[cfg(windows)]
    let bin_path = tmp.join("mock_agent.cmd");
    #[cfg(not(windows))]
    let bin_path = tmp.join("mock_agent");

    fs::write(&bin_path, "#!/bin/sh\necho 1.2.3\n").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(resolve_binary_in_dirs("mock_agent", std::slice::from_ref(&tmp)).is_none());

        fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let found = resolve_binary_in_dirs("mock_agent", std::slice::from_ref(&tmp));
    assert_eq!(found.as_deref(), Some(bin_path.as_path()));

    let _ = fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[test]
fn streams_ndjson_and_cancels_running_cli_child_promptly() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = env::temp_dir().join(format!("flash-ai-cli-stream-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1) Normal streaming script
    let ok_script = tmp.join("fake_claude.sh");
    fs::write(
        &ok_script,
        concat!(
            "#!/bin/sh\n",
            "cat >/dev/null\n",
            "printf '%s\\n' '{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello \"}}}'\n",
            "printf '%s\\n' '{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"CLI!\"}}}'\n",
            "printf '%s\\n' '{\"type\":\"result\",\"is_error\":false,\"result\":\"Hello CLI!\"}'\n",
        ),
    )
    .unwrap();
    fs::set_permissions(&ok_script, fs::Permissions::from_mode(0o755)).unwrap();

    let cancel = AtomicBool::new(false);
    let mut received = String::new();
    let res = stream_cli_process(
        AiProviderKind::ClaudeCli,
        &ok_script,
        &[],
        "hi",
        &cancel,
        Duration::from_secs(5),
        |chunk| {
            received.push_str(chunk);
            true
        },
    )
    .unwrap();
    assert!(res.finished);
    assert_eq!(received, "Hello CLI!");

    // 2) Cancel stops a slow child quickly
    let slow_script = tmp.join("slow_cli.sh");
    fs::write(
        &slow_script,
        "#!/bin/sh\nprintf '%s\\n' '{\"delta\":{\"text\":\"first\"}}'\nexec sleep 15\n",
    )
    .unwrap();
    fs::set_permissions(&slow_script, fs::Permissions::from_mode(0o755)).unwrap();

    let cancel2 = std::sync::Arc::new(AtomicBool::new(false));
    let cancel_trigger = std::sync::Arc::clone(&cancel2);
    let started = Instant::now();
    let mut got_first = String::new();
    let res2 = stream_cli_process(
        AiProviderKind::AgyCli,
        &slow_script,
        &[],
        "hi",
        &cancel2,
        Duration::from_secs(10),
        |chunk| {
            got_first.push_str(chunk);
            cancel_trigger.store(true, Ordering::Release);
            false
        },
    )
    .unwrap();
    assert!(!res2.finished);
    assert_eq!(got_first, "first");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "cancel should kill child immediately, took {:?}",
        started.elapsed()
    );

    // 3) External cancel stops a silent blocked child promptly via watchdog
    let silent_script = tmp.join("silent_cli.sh");
    fs::write(&silent_script, "#!/bin/sh\nexec sleep 15\n").unwrap();
    fs::set_permissions(&silent_script, fs::Permissions::from_mode(0o755)).unwrap();

    let ext_cancel = std::sync::Arc::new(AtomicBool::new(false));
    let ext_flag = std::sync::Arc::clone(&ext_cancel);
    let killer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        ext_flag.store(true, Ordering::Release);
    });
    let ext_started = Instant::now();
    let res3 = stream_cli_process(
        AiProviderKind::CodexCli,
        &silent_script,
        &[],
        "hi",
        &ext_cancel,
        Duration::from_secs(10),
        |_| true,
    )
    .unwrap();
    let _ = killer.join();
    assert!(!res3.finished);
    assert!(
        ext_started.elapsed() < Duration::from_secs(3),
        "external cancel should kill silent child via watchdog, took {:?}",
        ext_started.elapsed()
    );

    let _ = fs::remove_dir_all(&tmp);
}
