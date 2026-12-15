//! Hermetic tests for the signed loopback browser bridge, installer, Focus rule sync,
//! privacy filtering, and RPC protocol.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::clock::CoreClock;
use crate::focus::state::{FocusMode, FocusSession, FocusStatus, SnoozePolicy};

use super::focus_rules::{compile_focus_rules, normalize_focus_domain};
use super::installer::{
    BrowserFamily, InstallOptions, NATIVE_HOST_ID, build_launcher_script, detect_browsers,
    install_host, launcher_path, manifest_path, uninstall_host,
};
use super::privacy::{MAX_TAB_MARKDOWN_BYTES, blocked_reason_for_url, sanitize_markdown};
use super::{BrowserBridgeService, BrowserBridgeSettings};

fn make_session(status: FocusStatus, mode: FocusMode, urls: Vec<&str>) -> FocusSession {
    FocusSession {
        status,
        category_id: "deep-work".to_owned(),
        category_name: "Deep Work".to_owned(),
        mode,
        started_at_ms: 1_000,
        ends_at_ms: 61_000,
        paused_at_ms: 0,
        snooze_until_ms: 0,
        snooze_policy: SnoozePolicy::FiveMin,
        apps: Vec::new(),
        urls: urls.into_iter().map(str::to_owned).collect(),
        restore_apps: Vec::new(),
        pair_dimmer: false,
        pair_ambient: false,
        pair_pomodoro: false,
    }
}

#[test]
fn focus_rule_compilation_and_clear_on_inactive() {
    assert_eq!(
        normalize_focus_domain("https://www.X.com/home?ref=1"),
        Some("x.com".to_owned())
    );
    assert_eq!(
        normalize_focus_domain("*.reddit.com:443/r/rust"),
        Some("reddit.com".to_owned())
    );
    assert_eq!(normalize_focus_domain("notadomain"), None);

    let active = make_session(
        FocusStatus::Active,
        FocusMode::Block,
        vec![
            "https://www.youtube.com/watch?v=1",
            "x.com",
            "X.COM",
            "*.reddit.com",
        ],
    );
    let rules = compile_focus_rules(Some(&active), true);
    assert!(rules.active);
    assert_eq!(rules.mode, "block");
    assert_eq!(rules.domains, vec!["reddit.com", "x.com", "youtube.com"]);

    // Disabled setting clears immediately.
    let disabled = compile_focus_rules(Some(&active), false);
    assert!(!disabled.active);
    assert_eq!(disabled.domains, Vec::<String>::new());

    // Paused / Snoozed / Idle clear immediately.
    for status in [FocusStatus::Paused, FocusStatus::Snoozed, FocusStatus::Idle] {
        let s = make_session(status, FocusMode::Allow, vec!["docs.rs"]);
        let cleared = compile_focus_rules(Some(&s), true);
        assert!(!cleared.active);
        assert_eq!(cleared.domains, Vec::<String>::new());
    }

    // Allow mode compiles properly when active.
    let allow = make_session(FocusStatus::Active, FocusMode::Allow, vec!["docs.rs"]);
    let allow_rules = compile_focus_rules(Some(&allow), true);
    assert!(allow_rules.active);
    assert_eq!(allow_rules.mode, "allow");
    assert_eq!(allow_rules.domains, vec!["docs.rs"]);
}

#[test]
fn privacy_blocks_internal_and_sensitive_domains_and_caps_markdown() {
    assert_eq!(
        blocked_reason_for_url("chrome://settings", &[]),
        Some("internal_url")
    );
    assert_eq!(
        blocked_reason_for_url("https://my.1password.com/vault", &[]),
        Some("sensitive_domain")
    );
    assert_eq!(
        blocked_reason_for_url("https://accounts.google.com/signin", &[]),
        Some("sensitive_domain")
    );
    assert_eq!(
        blocked_reason_for_url(
            "https://intranet.corp.local/secret",
            &["corp.local".to_owned()]
        ),
        Some("sensitive_domain")
    );
    assert_eq!(
        blocked_reason_for_url("https://docs.rs/flash", &["corp.local".to_owned()]),
        None
    );

    let big = "a".repeat(MAX_TAB_MARKDOWN_BYTES + 500);
    let capped = sanitize_markdown(&big);
    assert_eq!(capped.len(), MAX_TAB_MARKDOWN_BYTES);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "hermetic temp-dir installer test covering detection, manifests, and uninstall"
)]
fn installer_writes_manifests_and_launcher_in_temp_dir_only() {
    let tmp = flash_testkit::Scratch::new("flash-core", "browser_installer");
    let data_dir = tmp.path().join("data");
    let fake_home = tmp.path().join("home");

    // Seed fake Chrome & Firefox directories inside temp home.
    #[cfg(target_os = "macos")]
    {
        let _ = fs::create_dir_all(
            fake_home
                .join("Library")
                .join("Application Support")
                .join("Google")
                .join("Chrome"),
        );
        let _ = fs::create_dir_all(
            fake_home
                .join("Library")
                .join("Application Support")
                .join("Mozilla"),
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = fs::create_dir_all(fake_home.join(".config").join("google-chrome"));
        let _ = fs::create_dir_all(fake_home.join(".mozilla"));
    }
    #[cfg(windows)]
    {
        let _ = fs::create_dir_all(
            fake_home
                .join("AppData")
                .join("Local")
                .join("Google")
                .join("Chrome"),
        );
        let _ = fs::create_dir_all(fake_home.join("AppData").join("Roaming").join("Mozilla"));
    }

    let detected = detect_browsers(&data_dir, Some(&fake_home));
    assert!(
        detected
            .iter()
            .any(|b| b.id == "chrome" && b.detected && !b.installed)
    );
    assert!(
        detected
            .iter()
            .any(|b| b.id == "firefox" && b.detected && !b.installed)
    );

    let opts = InstallOptions {
        browsers: Vec::new(),
        chromium_extension_ids: vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned()],
        flash_bin_path: Some(tmp.path().join("bin with 'quote'/flash")),
        register_windows_registry: false,
    };
    let report = install_host(&data_dir, Some(&fake_home), None, &opts);
    assert!(report.is_ok(), "install_host failed: {report:?}");
    let Ok(report) = report else {
        return;
    };
    assert!(report.installed.contains(&"chrome".to_owned()));
    assert!(report.installed.contains(&"firefox".to_owned()));

    let launcher = launcher_path(&data_dir);
    assert!(launcher.is_file());
    let Ok(script) = fs::read_to_string(&launcher) else {
        panic!("launcher unreadable");
    };
    assert!(script.contains("browser-host"));
    assert!(!script.contains("$(rm"));

    // Verify safe shell escaping for single quotes.
    let quoted = build_launcher_script(&tmp.path().join("a'b/flash"), &data_dir);
    assert!(quoted.is_ok());

    // Verify manifest JSON contents.
    let chrome_target = super::installer::SUPPORTED_BROWSERS
        .iter()
        .find(|t| t.id == "chrome");
    let firefox_target = super::installer::SUPPORTED_BROWSERS
        .iter()
        .find(|t| t.id == "firefox");
    assert!(chrome_target.is_some());
    assert!(firefox_target.is_some());
    if let Some(ct) = chrome_target {
        let mpath = manifest_path(&data_dir, &fake_home, ct);
        let Ok(raw) = fs::read_to_string(&mpath) else {
            panic!("missing chrome manifest");
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            panic!("invalid chrome manifest");
        };
        assert_eq!(val["name"], NATIVE_HOST_ID);
        assert_eq!(val["type"], "stdio");
        assert_eq!(ct.family, BrowserFamily::Chromium);
        assert!(val["allowed_origins"].is_array());
    }
    if let Some(ft) = firefox_target {
        let mpath = manifest_path(&data_dir, &fake_home, ft);
        let Ok(raw) = fs::read_to_string(&mpath) else {
            panic!("missing firefox manifest");
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            panic!("invalid firefox manifest");
        };
        assert_eq!(val["name"], NATIVE_HOST_ID);
        assert_eq!(val["allowed_extensions"][0], "browser@flashlauncher.app");
    }

    let removed = uninstall_host(&data_dir, Some(&fake_home), &[], false);
    assert!(removed.contains(&"chrome".to_owned()));
    assert!(removed.contains(&"firefox".to_owned()));
    assert!(!launcher.is_file());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end loopback bridge test covering auth, RPCs, focus sync, and shutdown"
)]
fn loopback_bridge_auth_rpcs_focus_push_and_shutdown_cleanup() {
    let tmp = flash_testkit::Scratch::new("flash-core", "browser_bridge_e2e");
    let data_dir = tmp.path().join("data");
    let fake_home = tmp.path().join("home");
    let clock = Arc::new(CoreClock::fixed(10_000));
    let mut svc = BrowserBridgeService::new(data_dir.clone(), Some(fake_home), None, clock);
    svc.set_register_windows_registry(false);

    // Zero background listener initially.
    let initial = svc.state_payload();
    assert!(!initial.running);
    assert_eq!(initial.port, 0);
    assert!(!data_dir.join("browser").join("bridge.json").exists());

    // Start bridge explicitly via command JSON.
    let start_resp = svc.handle_command_json(r#"{"op":"start_bridge"}"#);
    assert!(start_resp.is_ok());
    let state = svc.state_payload();
    assert!(state.running);
    assert!(state.port > 0);
    // Redacted state never includes the secret token.
    let Ok(state_str) = svc.state_json() else {
        panic!("state_json");
    };
    assert!(!state_str.contains("token"));

    let discovery_path = data_dir.join("browser").join("bridge.json");
    assert!(discovery_path.is_file());
    let Ok(raw_disc) = fs::read_to_string(&discovery_path) else {
        panic!("read bridge.json");
    };
    let Ok(disc) = serde_json::from_str::<serde_json::Value>(&raw_disc) else {
        panic!("parse bridge.json");
    };
    let port = u16::try_from(disc["port"].as_u64().unwrap_or(0)).unwrap_or(0);
    let token = disc["token"].as_str().unwrap_or("").to_owned();
    assert_eq!(port, state.port);
    assert_eq!(token.len(), 64);

    // 1. Bad token is rejected immediately.
    let Ok(mut bad_conn) = TcpStream::connect(("127.0.0.1", port)) else {
        panic!("connect bad");
    };
    assert!(
        bad_conn
            .write_all(b"{\"type\":\"auth\",\"token\":\"0000\"}\n")
            .is_ok()
    );
    let mut bad_reader = BufReader::new(bad_conn);
    let mut bad_reply = String::new();
    assert!(bad_reader.read_line(&mut bad_reply).is_ok());
    assert!(bad_reply.contains("auth_error"));

    // 2. Valid token authenticates, receives initial focus rules, and answers RPCs.
    let active_focus = make_session(FocusStatus::Active, FocusMode::Block, vec!["x.com"]);
    svc.sync_focus_session(Some(&active_focus));

    let Ok(mut conn) = TcpStream::connect(("127.0.0.1", port)) else {
        panic!("connect valid");
    };
    let _ = conn.set_read_timeout(Some(Duration::from_secs(3)));
    let auth_line = format!("{{\"type\":\"auth\",\"token\":\"{token}\"}}\n");
    assert!(conn.write_all(auth_line.as_bytes()).is_ok());
    let Ok(read_conn) = conn.try_clone() else {
        panic!("clone conn");
    };
    let mut reader = BufReader::new(read_conn);
    let mut auth_reply = String::new();
    assert!(reader.read_line(&mut auth_reply).is_ok());
    assert!(auth_reply.contains("auth_ok"));

    // Send hello + tabs_updated (sensitive & incognito tabs ignored, normal tab cached).
    assert!(
        conn.write_all(b"{\"type\":\"hello\",\"browser\":\"chrome\",\"version\":\"0.1.9\"}\n")
            .is_ok()
    );
    let mut focus_push = String::new();
    assert!(reader.read_line(&mut focus_push).is_ok());
    let Ok(focus_val) = serde_json::from_str::<serde_json::Value>(&focus_push) else {
        panic!("parse focus_push");
    };
    assert_eq!(focus_val["type"], "set_focus_rules");
    assert_eq!(focus_val["active"], false);
    assert_eq!(focus_val["domains"].as_array().map(Vec::len), Some(0));

    assert!(
        conn.write_all(
            concat!(
                "{\"type\":\"tabs_updated\",\"tabs\":[",
                "{\"id\":7,\"windowId\":1,\"url\":\"https://flashlauncher.app/docs\",\"title\":\"Flash Docs\",\"active\":true,\"incognito\":false},",
                "{\"id\":8,\"windowId\":1,\"url\":\"https://my.1password.com/vault\",\"title\":\"Vault\",\"active\":false,\"incognito\":false},",
                "{\"id\":9,\"windowId\":2,\"url\":\"https://secret.example.com/\",\"title\":\"Private\",\"active\":false,\"incognito\":true}",
                "]}\n"
            )
            .as_bytes()
        )
        .is_ok()
    );
    let _ = conn.flush();

    // Wait briefly for tabs_updated to reach the RAM-only hub cache.
    for _ in 0..40 {
        if !svc.cached_tabs().is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let cached = svc.cached_tabs();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].id, 7);
    assert_eq!(cached[0].title, "Flash Docs");

    // Spawn mock extension responder thread for RPCs.
    let ext_thread = thread::spawn(move || {
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            if let Ok(req) = serde_json::from_str::<serde_json::Value>(&line) {
                let kind = req["type"].as_str().unwrap_or("");
                let id = req["id"].as_str().unwrap_or("");
                let resp = match kind {
                    "get_active_tab" => serde_json::json!({
                        "type": "response",
                        "id": id,
                        "ok": true,
                        "result": {
                            "url": "https://flashlauncher.app/docs",
                            "title": "Flash Docs",
                            "tabId": 7,
                            "windowId": 1,
                            "incognito": false,
                            "markdown": "# Flash Docs\nHello browser bridge"
                        }
                    }),
                    "focus_tab" => serde_json::json!({
                        "type": "response",
                        "id": id,
                        "ok": true,
                        "result": {
                            "action": "focused",
                            "tabId": req["tabId"],
                            "windowId": req["windowId"],
                            "url": "https://flashlauncher.app/docs",
                            "title": "Flash Docs"
                        }
                    }),
                    "focus_or_open_tab" => serde_json::json!({
                        "type": "response",
                        "id": id,
                        "ok": true,
                        "result": {
                            "action": "focused",
                            "tabId": 7,
                            "windowId": 1,
                            "url": req["url"],
                            "title": "Flash Docs"
                        }
                    }),
                    "list_tabs" => serde_json::json!({
                        "type": "response",
                        "id": id,
                        "ok": true,
                        "result": {
                            "tabs": [
                                {"id": 7, "windowId": 1, "url": "https://flashlauncher.app/docs", "title": "Flash Docs", "active": true},
                                {"id": 8, "windowId": 1, "url": "https://my.1password.com/vault", "title": "Vault", "active": false}
                            ]
                        }
                    }),
                    "set_focus_rules" => {
                        line.clear();
                        continue;
                    }
                    _ => serde_json::json!({"type": "response", "id": id, "ok": false}),
                };
                if let Ok(encoded) = serde_json::to_string(&resp) {
                    let _ = conn.write_all(encoded.as_bytes());
                    let _ = conn.write_all(b"\n");
                    let _ = conn.flush();
                }
            }
            line.clear();
        }
    });

    let tab = svc.active_tab(true);
    assert!(tab.is_some());
    if let Some(t) = tab {
        assert_eq!(t.browser, "chrome");
        assert_eq!(t.url, "https://flashlauncher.app/docs");
        assert_eq!(t.title, "Flash Docs");
        assert_eq!(
            t.markdown.as_deref(),
            Some("# Flash Docs\nHello browser bridge")
        );
    }

    let focus_res = svc.focus_or_open_tab("https://flashlauncher.app/docs", None);
    assert!(focus_res.handled);
    assert_eq!(focus_res.action, "focused");
    assert_eq!(focus_res.tab_id, Some(7));

    let exact_res = svc.focus_tab(Some("chrome"), 7, Some(1));
    assert!(exact_res.handled);
    assert_eq!(exact_res.action, "focused");
    assert_eq!(exact_res.tab_id, Some(7));
    assert_eq!(exact_res.window_id, Some(1));

    // Sensitive 1Password tab is stripped from list_tabs!
    let tabs = svc.list_tabs();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].url, "https://flashlauncher.app/docs");

    // Pausing Focus clears rules.
    let paused = make_session(FocusStatus::Paused, FocusMode::Block, vec!["x.com"]);
    svc.sync_focus_session(Some(&paused));
    let paused_state = svc.state_payload();
    assert!(!paused_state.focus_rules_active);
    assert_eq!(paused_state.focus_domain_count, 0);

    // Shutdown stops server and deletes bridge.json.
    svc.shutdown();
    assert!(!discovery_path.exists());
    let _ = ext_thread.join();

    // Verify BrowserBridgeSettings defaults.
    let defs = BrowserBridgeSettings::default();
    assert!(defs.enabled);
    assert!(defs.allow_page_content);
    assert!(!defs.allow_incognito_context);
    assert!(defs.focus_website_blocking);
    assert_eq!(defs.prefer_existing_tab_match, "origin_path");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "integration test covering placeholders, quicklinks, @browser AI context, and Focus sync"
)]
fn browser_tab_placeholders_quicklink_prefer_existing_tab_and_at_browser_ai_context() {
    use crate::abi::QUICKLINK_OPENS_IN_DEFAULT;
    use crate::ai::context::detect_context_tags;
    use crate::core::{Core, CoreConfig};
    use crate::plugins::quicklinks::QuicklinkInput;
    use crate::plugins::snippets::SnippetRenderRequest;

    let tmp = flash_testkit::Scratch::new("flash-core", "browser_core_integration");
    let data_dir = tmp.path().join("data");
    let fake_home = tmp.path().join("home");
    let (events, rx) = crate::test_support::events::channel_sink();
    let Ok(core) = Core::new(CoreConfig {
        data_dir,
        home_dir: Some(fake_home),
        events: Some(events),
        snippet_templates: true,
        arguments: true,
        text_records: true,
        random_key: Some([7u8; 32]),
        ..CoreConfig::default()
    }) else {
        panic!("Core::new failed");
    };

    // Seed active browser tab snapshot in RAM-only cache (never logged).
    core.browser_bridge
        .set_cached_active_tab_for_test(Some(super::ActiveTabSnapshot {
            browser: "arc".to_owned(),
            url: "https://docs.rs/flash/latest".to_owned(),
            title: "Flash Crate Docs".to_owned(),
            markdown: Some("# Flash\nLocal-first launcher".to_owned()),
            tab_id: Some(42),
            window_id: Some(1),
            incognito: false,
            updated_at_ms: 1_000,
        }));

    // 1. Snippets `{browser-tab}`, `{browser-tab:url}`, `{browser-tab:title}`, `{browser-tab:markdown}`, format=...
    let req = SnippetRenderRequest::default();
    let rendered = core.snippet_render(
        "[{browser-tab:title}]({browser-tab}) | {browser-tab:url} | {browser-tab format=\"title\" | uppercase}\n{browser-tab:markdown}",
        &req,
    );
    assert!(rendered.is_ok(), "snippet_render failed: {rendered:?}");
    if let Ok(r) = rendered {
        assert_eq!(
            r.text,
            "[Flash Crate Docs](https://docs.rs/flash/latest) | https://docs.rs/flash/latest | FLASH CRATE DOCS\n# Flash\nLocal-first launcher"
        );
    }

    // 2. Quicklink with `{browser-tab}` placeholder and `prefer_existing_tab: true`.
    let qid = core.quicklink_put(&QuicklinkInput {
        id: 0,
        name: "Share Current Tab",
        link: "https://share.example.com/?url={browser-tab:url}&title={browser-tab:title}",
        open_with: "",
        tags: "Browser",
        opens_in: QUICKLINK_OPENS_IN_DEFAULT,
        prefer_existing_tab: true,
    });
    assert!(qid.is_ok(), "quicklink_put failed: {qid:?}");
    let Ok(qid) = qid else {
        return;
    };

    let list = core.quicklinks();
    assert!(list.is_ok());
    if let Ok(links) = list {
        let found = links.iter().find(|l| l.id == qid);
        assert!(found.is_some());
        if let Some(l) = found {
            assert!(l.prefer_existing_tab);
        }
    }

    let rendered_ql = core.quicklink_render(qid, &req);
    assert!(
        rendered_ql.is_ok(),
        "quicklink_render failed: {rendered_ql:?}"
    );
    if let Ok(rq) = rendered_ql {
        assert!(rq.prefer_existing_tab);
        assert_eq!(
            rq.link,
            "https://share.example.com/?url=https%3A%2F%2Fdocs.rs%2Fflash%2Flatest&title=Flash%20Crate%20Docs"
        );
    }

    // 3. `@browser` was removed from AI context; native `@window` replaces it cleanly.
    assert_eq!(
        detect_context_tags("Summarize @browser please"),
        [] as [&str; 0]
    );
    let ai_resp = core.ai_command_json(
        r#"{"op":"resolve_context","prompt":"Summarize @browser","context_tags":[]}"#,
    );
    assert!(ai_resp.is_ok(), "ai resolve_context failed: {ai_resp:?}");
    if let Ok(raw) = ai_resp {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            panic!("invalid ai resolve_context json");
        };
        assert!(val.get("wants_browser").is_none());
        assert_eq!(val["preamble"].as_str().unwrap_or(""), "");
    }

    // 4. Direct Root Search surfaces matching open browser tabs (capped at 5) and focuses on Enter.
    let mut seeded_tabs = Vec::new();
    for idx in 1..=7_i64 {
        seeded_tabs.push(super::BridgeTabInfo {
            browser: "chrome".to_owned(),
            id: 100 + idx,
            window_id: 1,
            url: format!("https://docs.rs/flash/page-{idx}"),
            title: format!("Flash Rust Guide {idx}"),
            active: idx == 1,
        });
    }
    core.browser_bridge.set_cached_tabs_for_test(seeded_tabs);

    let q_no = core
        .search(&crate::search::SearchRequest {
            text: "flash rust",
            scope: crate::abi::Scope::Root,
            limit: 20,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let mut found_block = None;
    for _ in 0..20 {
        if let Ok(crate::test_support::events::Got::Results {
            query_no,
            block_no,
            rows,
            ..
        }) = rx.recv_timeout(Duration::from_secs(3))
            && query_no == q_no
        {
            found_block = Some((block_no, rows));
            break;
        }
    }
    let (block_no, rows) = found_block.expect("expected Root search results block");
    let mut tab_rows = Vec::new();
    let mut first_tab_idx = None;
    for (idx, row) in rows.iter().enumerate() {
        if row.kind == crate::abi::RecordKind::Tab as u16 {
            if first_tab_idx.is_none() {
                first_tab_idx = Some(u32::try_from(idx).unwrap_or(0));
            }
            tab_rows.push((row.title.clone(), row.subtitle.clone()));
        }
    }
    assert_eq!(tab_rows.len(), 5, "root browser tabs must be capped at 5");
    assert_eq!(tab_rows[0].1, "docs.rs \u{00B7} Chrome");
    let action = core
        .activate(
            q_no,
            block_no,
            first_tab_idx.unwrap(),
            crate::abi::Pick::Primary,
        )
        .unwrap();
    assert!(
        matches!(action, crate::action::Action::BrowserTab(ref s) if s.starts_with("ext_focus\nchrome\n1\n"))
    );

    // Clearing cached tabs (e.g. on disconnect) removes them from Root Search immediately.
    core.browser_bridge.set_cached_tabs_for_test(Vec::new());
    core.shutdown();
}

#[test]
fn core_startup_never_autostarts_native_messaging_bridge_even_with_installed_launcher() {
    let tmp = flash_testkit::Scratch::new("flash-core", "browser_bridge_no_autostart");
    let data_dir = tmp.path().join("data");
    let fake_home = tmp.path().join("home");
    let launcher = launcher_path(&data_dir);
    if let Some(parent) = launcher.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&launcher, "#!/bin/sh\nexit 0\n").unwrap();

    let core = crate::Core::new(crate::CoreConfig {
        data_dir: data_dir.clone(),
        home_dir: Some(fake_home),
        random_key: Some([9u8; 32]),
        ..crate::CoreConfig::default()
    })
    .unwrap();

    let state = core.browser_bridge.state_payload();
    assert!(
        !state.running,
        "native messaging bridge must not auto-start on startup"
    );
    assert_eq!(state.port, 0);
    assert!(
        !data_dir.join("browser").join("bridge.json").exists(),
        "bridge.json discovery file must not be written on startup"
    );

    // Toggling the legacy `[browser].enabled` setting must also never auto-start the bridge.
    core.setting_set("browser.enabled", "false").unwrap();
    core.setting_set("browser.enabled", "true").unwrap();
    let after_toggle = core.browser_bridge.state_payload();
    assert!(!after_toggle.running);
    assert_eq!(after_toggle.port, 0);

    core.shutdown();
}
