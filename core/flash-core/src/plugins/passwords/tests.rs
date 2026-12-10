//! Unit tests for the 1Password and Bitwarden plugins and shared `Passwords` service.

use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_plugin_host::{RunOutcome, RunResult, RunSpec, RunStop, SecretBytes};
use flash_testkit::Scratch;

use crate::abi::{Pick, Scope, SecretKind, SecretOutcome, VaultStatus};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::program_runs::ProgramRunner;
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};

use super::bitwarden::{self, BW_QUICK_DEADLINE, BW_UNLOCK_DEADLINE, BwErrorKind, BwStatus};
use super::onepassword::{self, OP_APPROVAL_DEADLINE, OP_QUICK_DEADLINE, OpErrorKind};
use super::{Provider, words};

const BW_ID_1: &str = "11111111-2222-3333-4444-555555555555";
const BW_ID_2: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

#[derive(Clone)]
struct RecordedRun {
    purpose: &'static str,
}

type Handler = Box<dyn Fn(&RunSpec, &RunStop) -> RunResult + Send + Sync>;

struct FakeRunner {
    recorded: Mutex<Vec<RecordedRun>>,
    active: AtomicUsize,
    max_concurrent: AtomicUsize,
    handler: Handler,
}

impl FakeRunner {
    fn new(handler: impl Fn(&RunSpec, &RunStop) -> RunResult + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            recorded: Mutex::new(Vec::new()),
            active: AtomicUsize::new(0),
            max_concurrent: AtomicUsize::new(0),
            handler: Box::new(handler),
        })
    }

    fn recorded(&self) -> Vec<RecordedRun> {
        self.recorded.lock().unwrap().clone()
    }
}

impl ProgramRunner for FakeRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent.fetch_max(now, Ordering::SeqCst);
        self.recorded.lock().unwrap().push(RecordedRun {
            purpose: spec.purpose,
        });
        let result = (self.handler)(spec, stop);
        self.active.fetch_sub(1, Ordering::SeqCst);
        result
    }
}

fn secret_ok(stdout: &[u8]) -> RunResult {
    RunResult::secret(
        RunOutcome::Exited(0),
        SecretBytes::from_slice(stdout),
        SecretBytes::default(),
    )
}

fn secret_err(code: i32, stderr: &[u8]) -> RunResult {
    RunResult::secret(
        RunOutcome::Exited(code),
        SecretBytes::default(),
        SecretBytes::from_slice(stderr),
    )
}

fn req(scope: Scope, text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn wait_for<F>(rx: &std::sync::mpsc::Receiver<Got>, pred: F) -> Got
where
    F: Fn(&Got) -> bool,
{
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let rem = end.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for event");
        let got = rx.recv_timeout(rem).expect("timed out waiting for event");
        if pred(&got) {
            return got;
        }
    }
}

fn wait_for_results(
    rx: &std::sync::mpsc::Receiver<Got>,
    query_no: u64,
) -> (u64, Vec<String>, Vec<Row>) {
    let Got::Results {
        block_no,
        titles,
        rows,
        ..
    } = wait_for(
        rx,
        |e| matches!(e, Got::Results { query_no: q, .. } if *q == query_no),
    )
    else {
        unreachable!()
    };
    (block_no, titles, rows)
}

#[test]
fn onepassword_argv_is_exact() {
    let bin = Path::new("/usr/local/bin/op");
    let acc = onepassword::accounts_spec(bin);
    let list = onepassword::list_spec(bin, "ACCT123");
    let pw = onepassword::password_spec(bin, "ACCT123", "VAULT1", "ITEM1");
    let otp = onepassword::otp_spec(bin, "ACCT123", "VAULT1", "ITEM1");

    let args_of = |s: &RunSpec| -> Vec<String> {
        s.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };

    #[cfg(unix)]
    {
        assert_eq!(
            args_of(&acc),
            vec!["account", "list", "--format", "json", "--cache=false"]
        );
        assert_eq!(
            args_of(&list),
            vec![
                "item",
                "list",
                "--account",
                "ACCT123",
                "--categories",
                "Login,Password",
                "--format",
                "json",
                "--cache=false",
            ]
        );
        assert_eq!(
            args_of(&pw),
            vec![
                "read",
                "--no-newline",
                "--account",
                "ACCT123",
                "--cache=false",
                "op://VAULT1/ITEM1/password",
            ]
        );
        assert_eq!(
            args_of(&otp),
            vec![
                "item",
                "get",
                "ITEM1",
                "--vault",
                "VAULT1",
                "--account",
                "ACCT123",
                "--otp",
                "--cache=false",
            ]
        );
    }
    #[cfg(not(unix))]
    {
        assert_eq!(args_of(&acc), vec!["account", "list", "--format", "json"]);
        assert!(!args_of(&list).iter().any(|a| a.contains("--cache")));
        assert!(!args_of(&pw).iter().any(|a| a.contains("--cache")));
        assert!(!args_of(&otp).iter().any(|a| a.contains("--cache")));
    }
    assert!(acc.is_secret && list.is_secret && pw.is_secret && otp.is_secret);
}

#[test]
fn bitwarden_argv_and_env_secret_are_exact() {
    let bin = Path::new("/opt/homebrew/bin/bw");
    let status = bitwarden::status_spec(bin);
    let unlock = bitwarden::unlock_spec(bin, SecretBytes::from_slice(b"master-canary"));
    let sync = bitwarden::sync_spec(bin, SecretBytes::from_slice(b"session-canary"));
    let list = bitwarden::list_spec(bin, SecretBytes::from_slice(b"session-canary"));
    let pw = bitwarden::password_spec(bin, SecretBytes::from_slice(b"session-canary"), BW_ID_1);
    let otp = bitwarden::otp_spec(bin, SecretBytes::from_slice(b"session-canary"), BW_ID_1);
    let lock = bitwarden::lock_spec(bin, BW_QUICK_DEADLINE);

    let args_of = |s: &RunSpec| -> Vec<String> {
        s.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };

    assert_eq!(args_of(&status), vec!["status", "--nointeraction"]);
    assert_eq!(
        args_of(&unlock),
        vec![
            "unlock",
            "--passwordenv",
            "BW_PASSWORD",
            "--raw",
            "--nointeraction",
        ]
    );
    assert_eq!(args_of(&sync), vec!["sync", "--nointeraction"]);
    assert_eq!(args_of(&list), vec!["list", "items", "--nointeraction"]);
    assert_eq!(
        args_of(&pw),
        vec!["get", "password", BW_ID_1, "--nointeraction"]
    );
    assert_eq!(
        args_of(&otp),
        vec!["get", "totp", BW_ID_1, "--nointeraction"]
    );
    assert_eq!(args_of(&lock), vec!["lock", "--nointeraction"]);

    for spec in [&status, &unlock, &sync, &list, &pw, &otp, &lock] {
        assert_eq!(spec.env_remove, vec![OsString::from("BW_SESSION")]);
        assert!(!format!("{spec:?}").contains("master-canary"));
        assert!(!format!("{spec:?}").contains("session-canary"));
    }
    assert_eq!(unlock.env_secret[0].0, OsString::from("BW_PASSWORD"));
    assert_eq!(list.env_secret[0].0, OsString::from("BW_SESSION"));
}

#[test]
fn op_accounts_and_items_parse_and_validate_ids() {
    let accounts_json = br#"[
        {"account_uuid": "ACCT123", "shorthand": "personal"},
        {"account_uuid": "-bad-flag", "shorthand": "evil"},
        {"account_uuid": "", "shorthand": "empty"}
    ]"#;
    let (accounts, skipped) = onepassword::parse_accounts(accounts_json).unwrap();
    assert_eq!(accounts, vec!["ACCT123"]);
    assert_eq!(skipped, 2);

    let items_json = br#"[
        {"id": "ITEM1", "title": "GitHub", "vault": {"id": "V1", "name": "Work"}, "category": "LOGIN", "additional_information": "alice@example.com", "favorite": false, "extra_unknown": 42},
        {"id": "ITEM2", "title": "Alpha", "vault": {"id": "V1", "name": "Work"}, "category": "PASSWORD", "additional_information": "", "favorite": true},
        {"id": "--evil", "title": "Bad", "vault": {"id": "V1", "name": "Work"}, "category": "LOGIN"},
        {"id": "ITEM3", "title": "   ", "vault": {"id": "V1", "name": "Work"}, "category": "LOGIN"}
    ]"#;
    let (items, skipped_items) = onepassword::parse_items("ACCT123", items_json).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(skipped_items, 2);
    assert!(items[0].has_code);
    assert!(!items[1].has_code);
}

#[test]
fn bw_list_keeps_logins_and_discards_secrets() {
    let json = format!(
        r#"[
        {{"id": "{BW_ID_1}", "type": 1, "name": "GitHub", "favorite": true, "reprompt": 0, "notes": "NOTE-CANARY", "login": {{"username": "alice", "password": "PW-CANARY", "totp": "TOTP-SEED-CANARY"}}}},
        {{"id": "{BW_ID_2}", "type": 1, "name": "Bank", "favorite": false, "reprompt": 1, "login": {{"username": "bob", "password": "PW2-CANARY"}}}},
        {{"id": "{BW_ID_1}", "type": 2, "name": "Secure Note", "notes": "NOTE2-CANARY"}},
        {{"id": "not-a-uuid", "type": 1, "name": "Bad ID"}}
    ]"#
    );
    let (items, skipped) = bitwarden::parse_items(json.as_bytes()).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(skipped, 2);
    assert!(items[0].has_code);
    assert!(!items[0].asks_master_password);
    assert!(!items[1].has_code);
    assert!(items[1].asks_master_password);
    let debug = format!("{items:?}");
    assert!(!debug.contains("PW-CANARY"));
    assert!(!debug.contains("TOTP-SEED-CANARY"));
    assert!(!debug.contains("NOTE-CANARY"));
}

#[test]
fn bw_status_values_and_error_phrases_map_correctly() {
    assert_eq!(
        bitwarden::parse_status(br#"{"status":"unauthenticated"}"#),
        Ok(BwStatus::Unauthenticated)
    );
    assert_eq!(
        bitwarden::parse_status(br#"{"status":"locked"}"#),
        Ok(BwStatus::Locked)
    );
    assert_eq!(
        bitwarden::parse_status(br#"{"status":"unlocked"}"#),
        Ok(BwStatus::Unlocked)
    );
    assert_eq!(
        onepassword::classify_op_error(b"[ERROR] No accounts configured for use"),
        OpErrorKind::NoAccounts
    );
    assert_eq!(
        onepassword::classify_op_error(b"LostConnectionToApp"),
        OpErrorKind::NotReachable
    );
    assert_eq!(
        onepassword::classify_op_error(b"user cancelled authorization"),
        OpErrorKind::NotApproved
    );
    assert_eq!(
        onepassword::classify_op_error(b"no one-time password"),
        OpErrorKind::NoOtp
    );
    assert_eq!(
        bitwarden::classify_bw_error(b"Invalid master password."),
        BwErrorKind::WrongMasterPassword
    );
    assert_eq!(
        bitwarden::classify_bw_error(b"Premium status is required."),
        BwErrorKind::NoPremium
    );
    assert_eq!(
        words::timed_out(Provider::OnePassword, OP_APPROVAL_DEADLINE),
        "1Password did not answer within 2 minutes."
    );
    assert_eq!(
        words::timed_out(Provider::OnePassword, OP_QUICK_DEADLINE),
        "1Password did not answer within 30 seconds."
    );
    assert_eq!(
        words::timed_out(Provider::Bitwarden, BW_UNLOCK_DEADLINE),
        "Bitwarden did not answer within 1 minute."
    );
    assert_eq!(
        words::timed_out(Provider::Bitwarden, BW_QUICK_DEADLINE),
        "Bitwarden did not answer within 30 seconds."
    );
}

#[test]
fn scopes_require_bits_and_settings_validate_ranges() {
    let dir = Scratch::new("passwords", "optin");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        ..CoreConfig::default()
    })
    .unwrap();

    assert_eq!(
        core.search(&req(Scope::OnePassword, ""))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.search(&req(Scope::Bitwarden, "")).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.fetch_secret("1").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.unlock_passwords(b"pw").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.lock_passwords().unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.expire_passwords().unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    assert!(core.setting_set("onepassword.clear_after_s", "0").is_ok());
    assert!(core.setting_set("onepassword.clear_after_s", "90").is_ok());
    assert!(core.setting_set("onepassword.clear_after_s", "5").is_err());
    assert!(
        core.setting_set("onepassword.clear_after_s", "601")
            .is_err()
    );
    assert!(core.setting_set("bitwarden.lock_after_min", "1").is_ok());
    assert!(core.setting_set("bitwarden.lock_after_min", "480").is_ok());
    assert!(core.setting_set("bitwarden.lock_after_min", "0").is_err());
    assert!(core.setting_set("bitwarden.lock_after_min", "481").is_err());
}

#[test]
fn onepassword_end_to_end_load_fetch_ttl_and_scope_drop() {
    let dir = Scratch::new("passwords", "op_e2e");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::clone(&clock)),
        onepassword: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let runner = FakeRunner::new(|spec, _stop| {
        match spec.purpose {
        "onepassword.accounts" => secret_ok(br#"[{"account_uuid":"ACCT1"}]"#),
        "onepassword.list" => secret_ok(
            br#"[{"id":"ITEM1","title":"GitHub","vault":{"id":"V1","name":"Personal"},"category":"LOGIN","additional_information":"alice@example.com","favorite":true}]"#,
        ),
        "onepassword.secret" => {
            if spec.args.iter().any(|a| a == "--otp") {
                secret_ok(b"123456\n")
            } else {
                secret_ok(b"op-secret-pw\n")
            }
        }
        _ => secret_err(1, b"unexpected"),
    }
    });
    core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
        .unwrap();
    core.test_set_program("onepassword", Path::new("/fake/op"))
        .unwrap();

    // Off by default: no root entry row.
    let q_off = core.search(&req(Scope::Root, "1password")).unwrap();
    let (_, titles_off, _) = wait_for_results(&rx, q_off);
    assert!(!titles_off.iter().any(|t| t == "Search 1Password"));

    // Turn on.
    core.setting_set("onepassword.enabled", "true").unwrap();
    let q_root = core.search(&req(Scope::Root, "1password")).unwrap();
    let (_, titles_root, _) = wait_for_results(&rx, q_root);
    assert!(titles_root.iter().any(|t| t == "Search 1Password"));
    // Vault items never appear in root.
    assert!(!titles_root.iter().any(|t| t == "GitHub"));

    // Entry row accepts alias; item key is refused.
    assert!(
        core.alias_add("onepassword:onepassword.search", "1p")
            .is_ok()
    );
    assert_eq!(
        core.alias_add("onepassword:item.ACCT1.ITEM1", "gh")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );

    // Enter 1Password scope -> loads accounts & items.
    let q1 = core.search(&req(Scope::OnePassword, "")).unwrap();
    let _ = wait_for_results(&rx, q1);
    let (q2, block2) = loop {
        let q = core.search(&req(Scope::OnePassword, "git")).unwrap();
        let (block, titles, _) = wait_for_results(&rx, q);
        if titles == vec!["GitHub"] {
            break (q, block);
        }
        wait_for(&rx, |e| matches!(e, Got::Stale));
    };

    // Copy Username -> ordinary CopyText.
    let user_action = core.activate(q2, block2, 0, Pick::Username).unwrap();
    assert_eq!(
        user_action,
        Action::CopyText("alice@example.com".to_owned())
    );

    // Copy Password -> CopySecret(req_id).
    let Action::CopySecret(req_id) = core.activate(q2, block2, 0, Pick::Primary).unwrap() else {
        panic!("expected CopySecret");
    };

    // Leaving scope drops 1Password's list, but the secret request outlives the list!
    let q_leave = core.search(&req(Scope::Root, "")).unwrap();
    let _ = wait_for_results(&rx, q_leave);

    let run_id = core.fetch_secret(&req_id).unwrap();
    let Got::SecretReady {
        outcome,
        secret,
        kind,
        clear_after_ms,
        ..
    } = wait_for(
        &rx,
        |e| matches!(e, Got::SecretReady { run_id: r, .. } if *r == run_id),
    )
    else {
        unreachable!()
    };
    assert_eq!(outcome, SecretOutcome::Copied);
    assert_eq!(secret, "op-secret-pw");
    assert_eq!(kind, SecretKind::Password);
    assert_eq!(clear_after_ms, 90_000);
    assert_eq!(runner.max_concurrent.load(Ordering::SeqCst), 1);

    // Request cannot be fetched twice.
    assert_eq!(
        core.fetch_secret(&req_id).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn bitwarden_unlock_copy_expire_lock_and_quit() {
    let dir = Scratch::new("passwords", "bw_e2e");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::clone(&clock)),
        bitwarden: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let runner = FakeRunner::new(|spec, _stop| {
        match spec.purpose {
        "bitwarden.status" => secret_ok(br#"{"status":"locked"}"#),
        "bitwarden.unlock" => {
            if spec.env_secret[0].1.as_bytes() == b"correct-master" {
                secret_ok(b"session-token-123\n")
            } else {
                secret_err(1, b"Invalid master password.\n")
            }
        }
        "bitwarden.sync" => secret_ok(b"Syncing complete.\n"),
        "bitwarden.list" => secret_ok(
            format!(
                r#"[{{"id":"{BW_ID_1}","type":1,"name":"GitHub","favorite":false,"reprompt":0,"login":{{"username":"bob","totp":"SEED"}}}}]"#
            )
            .as_bytes(),
        ),
        "bitwarden.secret" => secret_ok(b"bw-pw-canary\n"),
        "bitwarden.lock" => secret_ok(b"Your vault is locked.\n"),
        _ => secret_err(1, b"unexpected"),
    }
    });
    core.test_set_program_runner(Arc::clone(&runner) as Arc<dyn ProgramRunner>)
        .unwrap();
    core.test_set_program("bitwarden", Path::new("/fake/bw"))
        .unwrap();
    core.setting_set("bitwarden.enabled", "true").unwrap();

    // Wrong master password posts Locked with words.
    let bad_run = core.unlock_passwords(b"wrong").unwrap();
    let Got::VaultState(bad_state) = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == bad_run),
    ) else {
        unreachable!()
    };
    assert_eq!(bad_state.status, VaultStatus::Locked);
    assert_eq!(bad_state.message, words::BW_WRONG_MASTER);

    // Correct master password posts Unlocked with 15 min deadline, then lists items.
    let ok_run = core.unlock_passwords(b"correct-master").unwrap();
    let Got::VaultState(ok_state) = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == ok_run),
    ) else {
        unreachable!()
    };
    assert_eq!(ok_state.status, VaultStatus::Unlocked);
    assert_eq!(ok_state.lock_after_ms, 15 * 60_000);
    wait_for(&rx, |e| matches!(e, Got::Stale));

    // Lock Bitwarden appears in root while unlocked.
    let q_lock = core.search(&req(Scope::Root, "lock bitwarden")).unwrap();
    let (_, titles_lock, _) = wait_for_results(&rx, q_lock);
    assert!(titles_lock.iter().any(|t| t == "Lock Bitwarden"));

    // Expire before deadline reposts remaining time.
    clock.set_fake(1_700_000_000_000 + 5 * 60_000);
    core.expire_passwords().unwrap();
    let Got::VaultState(rearmed) = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == 0 && s.status == VaultStatus::Unlocked),
    ) else {
        unreachable!()
    };
    assert_eq!(rearmed.lock_after_ms, 10 * 60_000);

    // Expire at deadline locks and queues bw lock.
    clock.set_fake(1_700_000_000_000 + 16 * 60_000);
    core.expire_passwords().unwrap();
    let Got::VaultState(locked) = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == 0 && s.status == VaultStatus::Locked),
    ) else {
        unreachable!()
    };
    assert_eq!(locked.status, VaultStatus::Locked);

    // Unlock again and verify shutdown runs bw lock.
    let ok_run2 = core.unlock_passwords(b"correct-master").unwrap();
    let _ = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == ok_run2),
    );
    wait_for(&rx, |e| matches!(e, Got::Stale));
    drop(core);

    let lock_calls = runner
        .recorded()
        .iter()
        .filter(|r| r.purpose == "bitwarden.lock")
        .count();
    assert!(lock_calls >= 2, "expected expire lock + shutdown lock");
}

#[test]
fn slot_of_respects_in_scope_and_avoids_entry_item_collision() {
    use super::view::{ParsedItem, PasswordCatalog, PasswordView};
    use crate::plugin::PluginView;

    let item = ParsedItem {
        account_id: "ACCT1".to_owned(),
        vault_id: "V1".to_owned(),
        vault_name: "Personal".to_owned(),
        item_id: "ITEM1".to_owned(),
        title: "GitHub".to_owned(),
        username: "alice".to_owned(),
        is_favourite: false,
        has_code: false,
        asks_master_password: false,
    };
    let catalog = Arc::new(PasswordCatalog::build(
        Provider::OnePassword,
        None,
        vec![item],
    ));

    let root_view = PasswordView {
        catalog: Arc::clone(&catalog),
        in_scope: false,
        enabled: true,
        bw_unlocked: false,
    };
    assert_eq!(root_view.slot_of("onepassword.search"), Some(0));
    assert_eq!(root_view.slot_of("item.ACCT1.ITEM1"), None);

    let scope_view = PasswordView {
        catalog,
        in_scope: true,
        enabled: true,
        bw_unlocked: false,
    };
    assert_eq!(scope_view.slot_of("onepassword.search"), None);
    assert_eq!(scope_view.slot_of("item.ACCT1.ITEM1"), Some(0));
}

fn start_bw_test_core(
    dir: &Path,
    runner: Arc<FakeRunner>,
) -> (Core, std::sync::mpsc::Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        onepassword: true,
        bitwarden: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.test_set_program_runner(runner as Arc<dyn ProgramRunner>)
        .unwrap();
    core.test_set_program("bitwarden", Path::new("/fake/bw"))
        .unwrap();
    core.setting_set("bitwarden.enabled", "true").unwrap();
    (core, rx)
}

#[test]
fn turning_bitwarden_off_drains_queued_unlock_and_unblocks_retry() {
    let dir = Scratch::new("passwords", "drain_unlock");
    let block_status = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let block_flag = Arc::clone(&block_status);
    let status_entered = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let entered_flag = Arc::clone(&status_entered);
    let runner = FakeRunner::new(move |spec, stop| match spec.purpose {
        "bitwarden.status" => {
            entered_flag.store(true, Ordering::Release);
            while block_flag.load(Ordering::Acquire) && !stop.is_stopped() {
                std::thread::sleep(Duration::from_millis(5));
            }
            if stop.is_stopped() {
                return RunResult::secret(
                    RunOutcome::Cancelled,
                    SecretBytes::default(),
                    SecretBytes::default(),
                );
            }
            secret_ok(br#"{"status":"locked"}"#)
        }
        "bitwarden.unlock" => secret_ok(b"sess-after-re-enable\n"),
        "bitwarden.sync" => secret_ok(b"Syncing complete.\n"),
        "bitwarden.list" => secret_ok(b"[]"),
        "bitwarden.lock" => secret_ok(b"Locked.\n"),
        _ => secret_err(1, b"unexpected"),
    });
    let (core, rx) = start_bw_test_core(dir.path(), Arc::clone(&runner));

    // Start a blocking `bitwarden.status`, then queue an `unlock_passwords` behind it.
    let q = core.search(&req(Scope::Bitwarden, "")).unwrap();
    let _ = wait_for_results(&rx, q);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !status_entered.load(Ordering::Acquire) {
        assert!(
            std::time::Instant::now() < deadline,
            "bitwarden.status did not start"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let dropped_run = core.unlock_passwords(b"pw").unwrap();

    // Turning Bitwarden off drains the queued unlock, resets `bw_unlock_in_flight`, and emits Locked.
    core.setting_set("bitwarden.enabled", "false").unwrap();
    let Got::VaultState(dropped_state) = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == dropped_run),
    ) else {
        unreachable!()
    };
    assert_eq!(dropped_state.status, VaultStatus::Locked);

    // Re-enabling Bitwarden allows a fresh unlock (not wedged with Busy).
    block_status.store(false, Ordering::Release);
    core.setting_set("bitwarden.enabled", "true").unwrap();
    let retry_run = core.unlock_passwords(b"pw").unwrap();
    let Got::VaultState(ok_state) = wait_for(
        &rx,
        |e| matches!(e, Got::VaultState(s) if s.run_id == retry_run),
    ) else {
        unreachable!()
    };
    assert_eq!(ok_state.status, VaultStatus::Unlocked);
}

#[test]
fn bitwarden_rechecks_status_after_leaving_scope_while_locked() {
    let dir = Scratch::new("passwords", "bw_recheck");
    let installed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let installed_flag = Arc::clone(&installed);
    let runner = FakeRunner::new(move |spec, _| match spec.purpose {
        "bitwarden.status" => {
            if installed_flag.load(Ordering::Acquire) {
                secret_ok(br#"{"status":"locked"}"#)
            } else {
                RunResult::secret(
                    RunOutcome::NotStarted,
                    SecretBytes::default(),
                    SecretBytes::default(),
                )
            }
        }
        _ => secret_err(1, b"unexpected"),
    });
    let (core, rx) = start_bw_test_core(dir.path(), Arc::clone(&runner));

    // First entry: `bw` not installed -> install status row.
    let q1 = core.search(&req(Scope::Bitwarden, "")).unwrap();
    let _ = wait_for_results(&rx, q1);
    loop {
        let q = core.search(&req(Scope::Bitwarden, "")).unwrap();
        let (_, titles, _) = wait_for_results(&rx, q);
        if titles.iter().any(|t| t.contains("Bitwarden CLI")) {
            break;
        }
        wait_for(&rx, |e| matches!(e, Got::Stale));
    }

    // Leave scope via `home()` (as panel hide does), then "install" `bw`.
    let _ = core.home(&crate::HomeRequest::default()).unwrap();
    installed.store(true, Ordering::Release);

    // Re-entering Bitwarden scope re-runs `bw status` and now shows the locked prompt.
    let q2 = core.search(&req(Scope::Bitwarden, "")).unwrap();
    let _ = wait_for_results(&rx, q2);
    loop {
        let q = core.search(&req(Scope::Bitwarden, "")).unwrap();
        let (_, titles, _) = wait_for_results(&rx, q);
        if titles.iter().any(|t| t.contains("Bitwarden is locked")) {
            break;
        }
        wait_for(&rx, |e| matches!(e, Got::Stale));
    }
}
