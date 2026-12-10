//! Unit and end-to-end tests for Pack-36 Batch 3 (`PACK36_C`):
//! Hosts & Local DNS Profiles (`Scope::HostsProfiles`) and Env & PATH Inspector (`Scope::EnvManager`).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::plugins::env_manager::EnvSnapshotOverride;
use crate::plugins::env_manager::inspect::{
    MASKED_VALUE, PathEntryStatus, audit_path_str, collect_env_vars, is_sensitive_key,
};
use crate::plugins::hosts_profiles::parser::{
    HostsMapping, HostsProfile, default_profiles, load_profiles, merge_managed_block,
    parse_hosts_content, preview_diff_summary, render_managed_block, save_profiles_atomic,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack36_c_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack36_c: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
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
            if parsed.query_no == q {
                return (q, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for query {q}");
}

#[test]
fn hosts_parser_handles_ipv4_ipv6_comments_and_disabled_lines() {
    let raw = "\
# Pure prose comment line\n\
\n\
127.0.0.1\tlocalhost   local.test # loopback\n\
::1       localhost6\n\
# 10.0.0.5  staging.internal # temporarily off\n\
not-an-ip  ignored.host\n\
";
    let entries = parse_hosts_content(raw);
    assert_eq!(entries.len(), 3);

    assert!(entries[0].enabled);
    assert_eq!(entries[0].ip, "127.0.0.1");
    assert_eq!(entries[0].hostnames, vec!["localhost", "local.test"]);
    assert_eq!(entries[0].comment, "loopback");

    assert!(entries[1].enabled);
    assert_eq!(entries[1].ip, "::1");
    assert_eq!(entries[1].hostnames, vec!["localhost6"]);

    assert!(!entries[2].enabled);
    assert_eq!(entries[2].ip, "10.0.0.5");
    assert_eq!(entries[2].hostnames, vec!["staging.internal"]);
    assert_eq!(entries[2].comment, "temporarily off");
}

#[test]
fn hosts_managed_block_round_trip_and_corrupt_profile_fallback() {
    let tmp = temp_dir_in("pack36c", "hosts-profiles");
    // Corrupt JSON safely falls back to starter defaults.
    fs::write(tmp.join("hosts_profiles.json"), "{ not-valid-json").expect("write corrupt");
    let loaded = load_profiles(&tmp);
    assert_eq!(loaded.len(), default_profiles().len());

    let custom = vec![HostsProfile {
        id: "dev-box".to_owned(),
        name: "Dev Box".to_owned(),
        description: "Test profile".to_owned(),
        entries: vec![HostsMapping {
            ip: "127.0.0.1".to_owned(),
            hostnames: vec!["api.dev.test".to_owned()],
            comment: "local api".to_owned(),
        }],
    }];
    save_profiles_atomic(&tmp, &custom).expect("save atomic");
    assert_eq!(load_profiles(&tmp), custom);

    let base = "127.0.0.1 localhost\n";
    let diff1 = preview_diff_summary(base, &custom[0]);
    assert!(diff1.contains("+1 in managed block"));

    let merged1 = merge_managed_block(base, &custom[0]);
    assert!(merged1.contains("127.0.0.1\tapi.dev.test # local api"));
    assert!(merged1.contains(&render_managed_block(&custom[0])));

    // Merging a second time replaces the existing block idempotently without duplicating it.
    let diff2 = preview_diff_summary(&merged1, &custom[0]);
    assert!(diff2.contains("updates managed block"));
    let merged2 = merge_managed_block(&merged1, &custom[0]);
    assert_eq!(merged1, merged2);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn env_sensitive_keyword_masking_and_path_audit() {
    let sensitive_names = [
        "OPENAI_API_KEY",
        "aws_secret_access",
        "GITHUB_TOKEN",
        "DB_PASSWORD",
        "OAUTH_HEADER",
        "GOOGLE_CREDENTIALS",
        "TLS_CERT_PEM",
        "SSH_PRIVATE_DATA",
        "SESSION_COOKIE",
        "USER_JWT_VALUE",
        "AZURE_PAT",
        "MY_PWD_VAL",
        "HMAC_SIGNING",
    ];
    for name in sensitive_names {
        assert!(is_sensitive_key(name), "expected {name} to be sensitive");
    }
    assert!(!is_sensitive_key("EDITOR"));
    assert!(!is_sensitive_key("LANG"));
    assert!(!is_sensitive_key("CARGO_HOME"));

    let vars = collect_env_vars(vec![
        ("GITHUB_TOKEN".to_owned(), "ghp_super_secret_999".to_owned()),
        ("EDITOR".to_owned(), "nvim".to_owned()),
    ]);
    assert_eq!(vars[0].name, "EDITOR");
    assert!(!vars[0].sensitive);
    assert_eq!(vars[0].display_value(), "nvim");
    assert_eq!(vars[1].name, "GITHUB_TOKEN");
    assert!(vars[1].sensitive);
    assert_eq!(vars[1].display_value(), MASKED_VALUE);
    assert!(!vars[1].display_value().contains("ghp_super_secret_999"));

    let sep = if cfg!(target_os = "windows") {
        ";"
    } else {
        ":"
    };
    let path_str = if cfg!(target_os = "windows") {
        format!(r"C:\Bin{sep}C:\Missing{sep}c:\bin\{sep}C:\Tools")
    } else {
        format!("/usr/bin{sep}/missing/dir{sep}/usr/bin/{sep}/usr/local/bin")
    };
    let audit = audit_path_str(&path_str, |p| {
        let s = p.to_string_lossy();
        !s.to_ascii_lowercase().contains("missing")
    });
    assert_eq!(audit.valid_count, 2);
    assert_eq!(audit.duplicate_count, 1);
    assert_eq!(audit.missing_count, 1);
    assert_eq!(audit.entries[0].status, PathEntryStatus::Valid);
    assert_eq!(audit.entries[1].status, PathEntryStatus::Missing);
    assert_eq!(audit.entries[2].status, PathEntryStatus::Duplicate);
    assert_eq!(audit.entries[3].status, PathEntryStatus::Valid);
    assert!(!audit.clean_path.to_ascii_lowercase().contains("missing"));
}

#[test]
fn pack36_c_scopes_end_to_end_and_concealed_secret_copy() {
    let tmp = temp_dir_in("pack36c", "e2e");
    let hosts_file = tmp.join("hosts");
    fs::write(&hosts_file, "127.0.0.1 localhost dev.local # local\n").expect("write hosts");

    let (core, rx) = open_pack36_c_core(&tmp, true);
    core.hosts_profiles_state()
        .expect("hosts state")
        .set_hosts_path(hosts_file);

    let sep = if cfg!(target_os = "windows") {
        ";"
    } else {
        ":"
    };
    let dir_ok = tmp.to_string_lossy().into_owned();
    let dir_missing = tmp.join("nope").to_string_lossy().into_owned();
    core.env_manager_state()
        .expect("env state")
        .set_override(EnvSnapshotOverride {
            path_value: format!("{dir_ok}{sep}{dir_missing}{sep}{dir_ok}"),
            existing_dirs: vec![dir_ok.clone()],
            vars: vec![
                ("APP_MODE".to_owned(), "development".to_owned()),
                (
                    "STRIPE_SECRET_KEY".to_owned(),
                    "sk_live_hidden_123".to_owned(),
                ),
            ],
        });

    // HostsProfiles: search parsed entry and copy IP via Pick::Alternate.
    let (q_hosts, b_hosts, rows_hosts) = search_rows(&core, &rx, Scope::HostsProfiles, "dev.local");
    assert_eq!(rows_hosts.len(), 1);
    assert!(rows_hosts[0].title.contains("dev.local"));
    let copy_ip = core
        .activate(q_hosts, b_hosts, 0, Pick::Alternate)
        .expect("copy ip");
    assert_eq!(copy_ip, Action::CopyText("127.0.0.1".to_owned()));

    // EnvManager: Copy Clean Deduplicated PATH.
    let (q_clean, b_clean, rows_clean) = search_rows(&core, &rx, Scope::EnvManager, "deduplicated");
    assert_eq!(rows_clean.len(), 1);
    let clean_act = core
        .activate(q_clean, b_clean, 0, Pick::Primary)
        .expect("copy clean");
    assert_eq!(clean_act, Action::CopyText(dir_ok));

    // EnvManager: secret var is masked in row subtitle and uses CopyConcealed on activate.
    let (q_sec, b_sec, rows_sec) = search_rows(&core, &rx, Scope::EnvManager, "STRIPE_SECRET_KEY");
    assert_eq!(rows_sec.len(), 1);
    assert_eq!(rows_sec[0].subtitle, MASKED_VALUE);
    assert!(!rows_sec[0].subtitle.contains("sk_live_hidden_123"));
    let sec_act = core
        .activate(q_sec, b_sec, 0, Pick::Primary)
        .expect("copy concealed");
    assert_eq!(
        sec_act,
        Action::CopyConcealed("sk_live_hidden_123".to_owned())
    );

    // EnvManager: normal var shows value and uses CopyText.
    let (q_norm, b_norm, rows_norm) = search_rows(&core, &rx, Scope::EnvManager, "APP_MODE");
    assert_eq!(rows_norm.len(), 1);
    assert_eq!(rows_norm[0].subtitle, "development");
    let norm_act = core
        .activate(q_norm, b_norm, 0, Pick::Primary)
        .expect("copy normal");
    assert_eq!(norm_act, Action::CopyText("development".to_owned()));

    // Gating off rejects both scopes.
    let off_tmp = temp_dir_in("pack36c", "off");
    let (off_core, _off_rx) = open_pack36_c_core(&off_tmp, false);
    for scope in [Scope::HostsProfiles, Scope::EnvManager] {
        assert!(
            off_core
                .search(&SearchRequest {
                    text: "",
                    scope,
                    limit: 0,
                    offset: 0,
                    plugin: "",
                    clip_kinds: 0,
                    tag: "",
                })
                .is_err()
        );
    }

    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&off_tmp);
}
