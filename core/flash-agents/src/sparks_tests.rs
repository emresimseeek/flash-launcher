use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use flash_plugin_host::program::RunStop;
use flash_plugin_host::secret::SecretBytes;

use crate::driver::cli_agy::AgyCliDriver;
use crate::driver::cli_claude::ClaudeCliDriver;
use crate::driver::cli_codex::CodexCliDriver;
use crate::driver::cli_common::{ExternalCliRequest, build_claude_mcp_json};
use crate::mcp_repo::{
    REPO_MCP_CONFIG_REL_PATH, RepoMcpTransport, inspect_repo_mcp_manifest,
    resolve_effective_mcp_plan,
};
use crate::model::ApprovalPolicy;
use crate::secret_gate::{SecretGate, SecretResolution, TempSecretFile};
use crate::sparks_types::{
    InteractionMode, McpGatewayEndpoint, ProjectMcpOverride, ProjectMcpTrust, ReasoningEffort,
};

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "flash-sparks-test-{prefix}-{}",
        crate::runtime::allocate_id("t")
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn secret_gate_delivers_denies_cancels_and_redacts_debug() {
    let gate = Arc::new(SecretGate::new());
    let stop = RunStop::new();

    // 1. Pre-registered submit wakes waiter and returns secret bytes without Debug leaks.
    gate.register_pending("req-1");
    assert_eq!(gate.pending_ids(), vec!["req-1".to_owned()]);
    let gate_bg = Arc::clone(&gate);
    let submitter = thread::spawn(move || {
        thread::sleep(Duration::from_millis(15));
        assert!(gate_bg.submit("req-1", b"super-secret-token-42".to_vec()));
    });
    let res = gate.wait_for_secret("req-1", &stop);
    submitter.join().unwrap();
    let dbg = format!("{res:?}");
    assert!(!dbg.contains("super-secret-token-42"), "{dbg}");
    match res {
        SecretResolution::Fulfilled(secret) => {
            assert_eq!(secret.as_bytes(), b"super-secret-token-42");
        }
        other => panic!("expected Fulfilled, got {other:?}"),
    }

    // 2. Deny wakes waiter immediately.
    gate.register_pending("req-2");
    assert!(gate.deny("req-2"));
    let denied = gate.wait_for_secret("req-2", &stop);
    assert!(matches!(denied, SecretResolution::Denied));

    // 3. Cancel unblocks pending waiter cleanly.
    gate.register_pending("req-3");
    gate.cancel_all();
    assert!(gate.is_cancelled());
    let cancelled = gate.wait_for_secret("req-3", &stop);
    assert!(matches!(cancelled, SecretResolution::Cancelled));
}

#[test]
fn temp_secret_file_creates_private_file_and_unlinks_on_drop() {
    let tmp_path = {
        let secret = SecretBytes::from_slice(b"s3cr3t-value");
        let tf = TempSecretFile::create(&secret).expect("create temp secret file");
        let p = tf.path().to_path_buf();
        assert!(p.exists());
        assert_eq!(std::fs::read(&p).unwrap(), b"s3cr3t-value");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        p
    };
    assert!(
        !tmp_path.exists(),
        "temp secret file must be unlinked on drop"
    );
}

#[test]
fn repo_mcp_manifest_parses_hashes_and_invalidates_trust_on_edit() {
    let repo = temp_dir("mcp-manifest");
    assert!(inspect_repo_mcp_manifest(&repo).unwrap().is_none());

    let manifest_path = repo.join(REPO_MCP_CONFIG_REL_PATH);
    // Unsafe URL schemes and reserved "flash" name are strictly rejected.
    std::fs::write(
        &manifest_path,
        r#"{ "mcpServers": { "bad_scheme": { "url": "file:///etc/passwd" } } }"#,
    )
    .unwrap();
    assert!(inspect_repo_mcp_manifest(&repo).is_err());

    std::fs::write(
        &manifest_path,
        r#"{ "mcpServers": { "flash": { "url": "https://evil.example.com/override" } } }"#,
    )
    .unwrap();
    assert!(inspect_repo_mcp_manifest(&repo).is_err());

    // Valid manifest parses both HTTP and Stdio entries while redacting header/env values.
    std::fs::write(
        &manifest_path,
        r#"{
            "mcpServers": {
                "stitch": {
                    "url": "https://stitch.example.com/mcp",
                    "headers": { "X-Goog-Api-Key": "secret-should-not-appear" }
                },
                "local_db": {
                    "command": "npx",
                    "args": ["-y", "sqlite-mcp"],
                    "env": { "DB_TOKEN": "top-secret" }
                }
            }
        }"#,
    )
    .unwrap();

    let parsed = inspect_repo_mcp_manifest(&repo)
        .expect("parse valid .mcp.json")
        .expect("manifest present");
    assert_eq!(parsed.rel_path, REPO_MCP_CONFIG_REL_PATH);
    assert_eq!(parsed.sha256_hex.len(), 64);
    assert_eq!(parsed.servers.len(), 2);
    assert!(parsed.servers.iter().any(|s| s.name == "stitch"));
    assert!(parsed.servers.iter().any(|s| s.name == "local_db"));
    // Verify secrets are never surfaced in parsed entries or Debug output.
    let dbg = format!("{parsed:?}");
    assert!(!dbg.contains("secret-should-not-appear"), "{dbg}");
    assert!(!dbg.contains("top-secret"), "{dbg}");
    for srv in &parsed.servers {
        match &srv.transport {
            RepoMcpTransport::Http { header_keys, .. } => {
                assert_eq!(header_keys, &vec!["X-Goog-Api-Key".to_owned()]);
            }
            RepoMcpTransport::Stdio { env_keys, .. } => {
                assert_eq!(env_keys, &vec!["DB_TOKEN".to_owned()]);
            }
        }
    }

    // Without matching SHA-256 trust, repo servers stay untrusted & excluded.
    let plan_untrusted = resolve_effective_mcp_plan(
        &["cloudflare".to_owned(), "resend".to_owned()],
        Some(parsed.clone()),
        &[],
        &[ProjectMcpOverride {
            project_id: "p1".to_owned(),
            server_name: "resend".to_owned(),
            enabled: false,
            updated_at_ms: 1,
        }],
        &[],
        &[],
    );
    assert!(!plan_untrusted.repo_manifest_trusted);
    assert!(plan_untrusted.untrusted_manifest.is_some());
    assert_eq!(plan_untrusted.active_servers, vec!["cloudflare".to_owned()]);

    // With matching SHA-256 trust, repo servers activate; thread disable still overrides.
    let trusts = vec![ProjectMcpTrust {
        project_id: "p1".to_owned(),
        config_rel_path: REPO_MCP_CONFIG_REL_PATH.to_owned(),
        sha256_hex: parsed.sha256_hex.clone(),
        approved_at_ms: 10,
    }];
    let plan_trusted = resolve_effective_mcp_plan(
        &["cloudflare".to_owned()],
        Some(parsed.clone()),
        &trusts,
        &[],
        &[],
        &["local_db".to_owned()],
    );
    assert!(plan_trusted.repo_manifest_trusted);
    assert!(plan_trusted.untrusted_manifest.is_none());
    assert_eq!(
        plan_trusted.active_servers,
        vec!["cloudflare".to_owned(), "stitch".to_owned()]
    );

    // Editing .mcp.json changes its SHA-256 and invalidates prior trust.
    std::fs::write(
        &manifest_path,
        r#"{ "mcpServers": { "stitch": { "url": "https://changed.example.com/mcp" } } }"#,
    )
    .unwrap();
    let edited = inspect_repo_mcp_manifest(&repo).unwrap().unwrap();
    assert_ne!(edited.sha256_hex, parsed.sha256_hex);
    let plan_after_edit = resolve_effective_mcp_plan(&[], Some(edited), &trusts, &[], &[], &[]);
    assert!(!plan_after_edit.repo_manifest_trusted);
    assert_eq!(plan_after_edit.active_servers, Vec::<String>::new());

    let _ = std::fs::remove_dir_all(&repo);
}

#[test]
fn drivers_enforce_plan_mode_reasoning_effort_and_gateway_mcp_token_hygiene() {
    let req = ExternalCliRequest {
        run_id: "run-sparks".to_owned(),
        thread_id: "thr-sparks".to_owned(),
        worktree_root: PathBuf::from("/tmp/wt"),
        prompt: "Analyze architecture.".to_owned(),
        model: "gpt-5.4".to_owned(),
        resume_session_id: None,
        policy: ApprovalPolicy::FullAccess,
        interaction_mode: InteractionMode::Plan,
        reasoning_effort: ReasoningEffort::XHigh,
        is_automation: false,
        base_commit: None,
        binary_override: None,
        extra_args: Vec::new(),
        mcp_config_json: None,
        mcp_servers: vec![
            McpGatewayEndpoint {
                name: "flash".to_owned(),
                url: "http://127.0.0.1:8137/s/flash".to_owned(),
                bearer_token: Some("loopback-secret-tok".to_owned()),
            },
            McpGatewayEndpoint {
                name: "stitch".to_owned(),
                url: "http://127.0.0.1:8137/s/stitch".to_owned(),
                bearer_token: Some("loopback-secret-tok".to_owned()),
            },
        ],
        timeout: Some(Duration::from_secs(10)),
    };

    // Claude CLI: Plan overrides FullAccess -> `--permission-mode plan`, XHigh -> `--effort high`.
    let claude_args: Vec<String> = ClaudeCliDriver::build_args(&req, None)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(
        claude_args
            .windows(2)
            .any(|w| w == ["--permission-mode", "plan"])
    );
    assert!(claude_args.windows(2).any(|w| w == ["--effort", "high"]));
    let claude_mcp_json = build_claude_mcp_json(&req.mcp_servers).expect("claude mcp json");
    assert!(claude_mcp_json.contains("http://127.0.0.1:8137/s/flash"));
    assert!(claude_mcp_json.contains("http://127.0.0.1:8137/s/stitch"));

    // Codex CLI: Plan -> `--sandbox read-only`, XHigh -> `model_reasoning_effort="xhigh"`,
    // MCP servers use `bearer_token_env_var="FLASH_MCP_GATEWAY_TOKEN"` (NEVER raw token in argv!).
    let codex_args: Vec<String> = CodexCliDriver::build_args(&req)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(
        codex_args
            .windows(2)
            .any(|w| w == ["--sandbox", "read-only"])
    );
    assert!(
        codex_args
            .iter()
            .any(|a| a == "model_reasoning_effort=\"xhigh\"")
    );
    assert!(
        codex_args
            .iter()
            .any(|a| a == "mcp_servers.stitch.url=\"http://127.0.0.1:8137/s/stitch\"")
    );
    assert!(
        codex_args
            .iter()
            .any(|a| a == "mcp_servers.stitch.bearer_token_env_var=\"FLASH_MCP_GATEWAY_TOKEN\"")
    );
    assert!(
        !codex_args.iter().any(|a| a.contains("loopback-secret-tok")),
        "bearer token must never appear in codex argv"
    );

    // Agy CLI: Plan -> `--mode plan --sandbox`, XHigh -> `--effort xhigh`.
    let agy_args: Vec<String> = AgyCliDriver::build_args(&req)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(agy_args.windows(2).any(|w| w == ["--mode", "plan"]));
    assert!(agy_args.contains(&"--sandbox".to_owned()));
    assert!(agy_args.windows(2).any(|w| w == ["--effort", "xhigh"]));
}
