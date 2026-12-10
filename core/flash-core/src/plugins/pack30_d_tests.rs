//! Integration, security, and privacy-redaction tests for Pack-30 Batch 4 (`PACK30_D`):
//! Offline `.env` Diff & Template Validator (`Scope::EnvDiff`) and
//! Offline HTTP/cURL & Query-String Inspector (`Scope::HttpInspector`).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::env_diff::engine::{
    EnvFindingKind, MAX_ENV_FILE_BYTES, evaluate_query, read_safe_env_file,
};
use crate::plugins::http_inspector::parser::{REDACTED, inspect_input};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack30_d_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().expect("lock").send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack30_d: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    text: &str,
    scope: Scope,
) -> (u64, u64, Vec<Row>) {
    let qno = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search");
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        let remain = deadline.saturating_duration_since(Instant::now());
        if let Ok(Event::Results(block)) = rx.recv_timeout(remain) {
            let parsed = read_block(&block);
            if parsed.query_no == qno {
                return (qno, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for results for query_no={qno}");
}

#[test]
fn env_diff_detects_all_finding_kinds_and_never_leaks_any_secret_value() {
    const SECRET_API: &str = "sk_live_SUPER_SECRET_99999";
    const SECRET_DB: &str = "postgres://admin:UltraSecretPass!@db.local/prod";
    const BROKEN_SECRET: &str = "BROKEN_LINE_SECRET_TOKEN_XYZ";

    let input = format!(
        "API_KEY={SECRET_API}\nDATABASE_URL={SECRET_DB}\nEMPTY_VAR=\nDUP_KEY=first\nDUP_KEY=second\nEXTRA_TOKEN=extra_val_777\n{BROKEN_SECRET}\n---\nAPI_KEY=\nDATABASE_URL=\nMISSING_SECRET=\n"
    );
    let report = evaluate_query(&input).expect("evaluate");
    assert!(report.compared_pair);
    assert_eq!(report.missing_keys, vec!["MISSING_SECRET".to_owned()]);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == EnvFindingKind::Missing && f.key == "MISSING_SECRET")
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == EnvFindingKind::Empty && f.key == "EMPTY_VAR")
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == EnvFindingKind::Duplicate && f.key == "DUP_KEY")
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == EnvFindingKind::Invalid)
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == EnvFindingKind::Extra && f.key == "EXTRA_TOKEN")
    );

    let stub = report.missing_keys_stub();
    assert_eq!(stub, "MISSING_SECRET=");

    let text = report.format_redacted_report();
    assert!(text.contains("set (13 chars)"));
    assert!(!text.contains(SECRET_API));
    assert!(!text.contains(SECRET_DB));
    assert!(!text.contains(BROKEN_SECRET));
    assert!(!text.contains("extra_val_777"));
    assert!(!stub.contains(SECRET_API));
}

#[test]
fn env_diff_file_reader_refuses_traversal_and_oversized_files() {
    let dir = temp_dir_in("pack30-d", "env-safety");
    fs::create_dir_all(&dir).unwrap();

    // Parent traversal refused.
    assert!(read_safe_env_file(Path::new("../secret.env"), ".env").is_err());

    // Oversized file (> 512 KiB) refused.
    let big = dir.join("big.env");
    let cap = usize::try_from(MAX_ENV_FILE_BYTES).unwrap() + 64;
    fs::write(&big, vec![b'A'; cap]).unwrap();
    assert!(read_safe_env_file(&big, ".env").is_err());

    // Valid pair works cleanly.
    let env_f = dir.join(".env");
    let tpl_f = dir.join(".env.example");
    fs::write(&env_f, "JWT_SECRET=my_super_secret_jwt_12345\n").unwrap();
    fs::write(&tpl_f, "JWT_SECRET=\nSMTP_PASS=\n").unwrap();

    let pair = format!("{} | {}", env_f.display(), tpl_f.display());
    let rep = evaluate_query(&pair).expect("file pair");
    assert_eq!(rep.missing_keys, vec!["SMTP_PASS".to_owned()]);
    assert!(
        !rep.format_redacted_report()
            .contains("my_super_secret_jwt_12345")
    );
}

#[test]
fn http_inspector_parses_curl_redacts_secrets_and_summarizes_json_keys_only() {
    const BEARER: &str = "Bearer eyJhbGciOiJIUzI1NiJ9.TOP_SECRET_JWT";
    const API_KEY: &str = "live_key_987654321";
    const BASIC_PASS: &str = "alice:SuperSecretBasicPass!";
    const BODY_SECRET: &str = "card_number_4242_secret";

    let cmd = format!(
        "curl -X POST 'https://api.example.com/v2/orders?z=hello%20world&api_key={API_KEY}&a=1' -H 'Authorization: {BEARER}' -H 'Content-Type: application/json' -u '{BASIC_PASS}' --data-raw '{{\"amount\":42,\"secret_card\":\"{BODY_SECRET}\"}}'"
    );
    let parsed = inspect_input(&cmd).expect("parse curl");
    assert_eq!(parsed.method, "POST");
    assert_eq!(parsed.clean_url, "https://api.example.com/v2/orders");
    assert_eq!(parsed.query_params.len(), 3);
    // Sorted alphabetically: a, api_key, z
    assert_eq!(parsed.query_params[0].name, "a");
    assert_eq!(parsed.query_params[0].value, "1");
    assert_eq!(parsed.query_params[1].name, "api_key");
    assert_eq!(parsed.query_params[1].value, REDACTED);
    assert_eq!(parsed.query_params[2].name, "z");
    assert_eq!(parsed.query_params[2].value, "hello world");

    let body = parsed.body.as_ref().expect("body summary");
    assert_eq!(
        body.json_keys,
        vec!["amount".to_owned(), "secret_card".to_owned()]
    );

    let fetch = parsed.format_fetch_snippet();
    let report = parsed.format_report();
    for out in [&fetch, &report] {
        assert!(out.contains(REDACTED));
        assert!(!out.contains(BEARER));
        assert!(!out.contains(API_KEY));
        assert!(!out.contains(BASIC_PASS));
        assert!(!out.contains(BODY_SECRET));
    }
}

#[test]
fn pack30_d_core_roundtrip_actions_and_gating() {
    let dir = temp_dir_in("pack30-d", "core-roundtrip");
    let (core, rx) = open_pack30_d_core(&dir.join("data"), true);

    let (q_env, b_env, env_rows) = search_rows(
        &core,
        &rx,
        "API_KEY=RawSecretValue999\\n---\\nAPI_KEY=\\nMISSING_KEY=",
        Scope::EnvDiff,
    );
    assert!(env_rows.len() >= 2);
    let stub = core.activate(q_env, b_env, 0, Pick::Primary).expect("stub");
    assert_eq!(stub, Action::CopyText("MISSING_KEY=".to_owned()));
    let rep = core
        .activate(q_env, b_env, 0, Pick::Alternate)
        .expect("report");
    assert!(matches!(rep, Action::CopyText(s) if !s.contains("RawSecretValue999")));

    let (q_http, b_http, http_rows) = search_rows(
        &core,
        &rx,
        "curl -H 'Authorization: Bearer SecretTok123' https://api.example.com/v1/items?q=a%20b",
        Scope::HttpInspector,
    );
    assert!(http_rows.len() >= 3);
    let clean = core
        .activate(q_http, b_http, 0, Pick::Primary)
        .expect("clean url");
    assert_eq!(
        clean,
        Action::CopyText("https://api.example.com/v1/items".to_owned())
    );
    let fetch = core
        .activate(q_http, b_http, 0, Pick::Alternate)
        .expect("fetch");
    assert!(
        matches!(fetch, Action::CopyText(s) if s.contains(REDACTED) && !s.contains("SecretTok123"))
    );
    let http_rep = core
        .activate(q_http, b_http, 0, Pick::Action3)
        .expect("http report");
    assert!(
        matches!(http_rep, Action::CopyText(s) if s.contains(REDACTED) && !s.contains("SecretTok123"))
    );

    // Gated off when pack30_d is false.
    let (off_core, _off_rx) = open_pack30_d_core(&dir.join("off"), false);
    for scope in [Scope::EnvDiff, Scope::HttpInspector] {
        let err = off_core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .expect_err("gated off");
        assert!(matches!(err, Error::InvalidArgument { .. }));
    }
}
