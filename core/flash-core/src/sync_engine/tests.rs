//! Unit and integration tests for the client sync engine.

use std::sync::{Arc, Mutex};

use flash_types::sync::ItemKind;

use super::apply::ensure_record_ids;
use super::cycle::{
    run_conflict_resolve, run_conflicts_fetch, run_cycle, run_cycle_resync, run_erase,
};
use super::fake_api::{FakeSyncServerState, FakeSyncTransport};
use super::ids::{
    RecordIdMap, next_record_id, seed_quicklink_id, setting_item_key, snippet_item_key,
    translate_value_incoming, translate_value_outgoing,
};
use super::values::{
    decode_quicklink, decode_snippet, encode_quicklink, encode_setting, encode_snippet,
    serialize_extra,
};
use super::worker_glue::{SyncWorkerOp, SyncWorkerState};
use super::{
    SYNC_PUSH_MAX_WAIT_S, SYNC_PUSH_QUIET_S, SyncConflictAction, SyncConflictEntry, SyncLocal,
    SyncReason, SyncShared, SyncState, push_deadline,
};
use crate::clock::CoreClock;
use crate::cloud::origin::Origin;
use crate::dangling::Dangling;
use crate::devtools::random::RandomStream;
use crate::plugins::quicklinks::QuicklinksPlugin;
use crate::plugins::snippets::SnippetsPlugin;
use crate::root::RootRulesHolder;
use crate::search::Shared;
use crate::settings::{ItemRefs, SettingsService, SettingsStart, SyncRule, Value};
use crate::shortcuts::Shortcuts;
use crate::test_support::start::temp_dir;
use crate::writer;

struct SyncHarness {
    _dir: std::path::PathBuf,
    local: SyncLocal,
    _writer_handle: crate::writer::WriterHandle,
}

impl SyncHarness {
    fn new(name: &str, random_byte: u8) -> Self {
        let dir = temp_dir(name);
        let db_dir = crate::core::db_dir(&dir);
        std::fs::create_dir_all(&db_dir).unwrap();
        let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
        let opened = flash_store::open(
            &db_dir,
            flash_store::CivilDate {
                year: 2026,
                month: 12,
                day: 5,
            },
        )
        .unwrap();
        let search = Shared::new();
        let (writer_handle, _join) =
            writer::spawn(opened.writer, Arc::clone(&search), 1, dir.clone()).unwrap();
        let shortcuts = Arc::new(Shortcuts::new());
        let snippets = Arc::new(SnippetsPlugin::new());
        let quicklinks = Arc::new(QuicklinksPlugin::new());
        let random = Arc::new(RandomStream::new([random_byte; 32]));
        snippets.set_sync_random(Arc::clone(&random));
        quicklinks.set_sync_random(Arc::clone(&random));
        let plugins: Arc<[Arc<dyn crate::plugin::Plugin>]> = Arc::from(vec![
            Arc::clone(&snippets) as Arc<dyn crate::plugin::Plugin>,
            Arc::clone(&quicklinks) as Arc<dyn crate::plugin::Plugin>,
        ]);
        let root_rules = Arc::new(RootRulesHolder::new(Arc::clone(&plugins), 1));
        let dangling = Arc::new(Dangling::new(&plugins, &shortcuts, &search));
        let settings = Arc::new(
            SettingsService::start(SettingsStart {
                dir: &dir,
                plugins,
                shared: Arc::clone(&search),
                developer_mode: None,
                shortcuts: Arc::clone(&shortcuts),
                dangling: Arc::clone(&dangling),
                root_rules,
                core_id: 1,
            })
            .unwrap(),
        );
        let shared = Arc::new(SyncShared::new(settings.sync_settings()));
        let notes = Arc::new(crate::notes::NotesService::new(
            db_dir.clone(),
            Some(writer_handle.clone()),
            Arc::clone(&clock),
            Some(Arc::clone(&random)),
            Arc::clone(&search),
        ));
        let local = SyncLocal {
            db_dir,
            writer: Arc::new(writer_handle.clone()),
            settings,
            snippets: Some(snippets),
            quicklinks: Some(quicklinks),
            notes: Some(notes),
            shortcuts,
            dangling,
            search,
            random,
            clock,
            shared,
            host: None,
        };
        Self {
            _dir: dir,
            local,
            _writer_handle: writer_handle,
        }
    }

    fn enable_sync(&self) {
        self.local.settings.set("sync.enabled", "true").unwrap();
        self.local
            .shared
            .update_settings(self.local.settings.sync_settings());
    }
}

fn origin() -> Origin {
    crate::cloud::origin::parse_development_origin("http://127.0.0.1:8080").unwrap()
}

#[test]
fn push_deadline_uses_quiet_window_capped_by_max_wait_and_retry_after() {
    assert_eq!(push_deadline(None, None, None), None);
    assert_eq!(
        push_deadline(Some(100), Some(100), None),
        Some(100 + SYNC_PUSH_QUIET_S)
    );
    assert_eq!(
        push_deadline(Some(100), Some(140), None),
        Some(100 + SYNC_PUSH_MAX_WAIT_S)
    );
    assert_eq!(push_deadline(Some(100), Some(100), Some(200)), Some(200));
}

#[test]
fn seed_quicklink_ids_are_deterministic_and_32_hex_chars() {
    let g1 = seed_quicklink_id("Google");
    let g2 = seed_quicklink_id("Google");
    let d1 = seed_quicklink_id("DuckDuckGo");
    assert_eq!(g1, g2);
    assert_ne!(g1, d1);
    assert_eq!(g1.len(), 32);
    assert!(g1.bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn reference_translation_roundtrips_and_returns_none_for_missing_record() {
    let mut map_a = RecordIdMap::default();
    map_a.insert_snippet(7, "0123456789abcdef0123456789abcdef".into());
    let mut map_b = RecordIdMap::default();
    map_b.insert_snippet(42, "0123456789abcdef0123456789abcdef".into());

    let local_pins = Value::Array(vec![
        Value::String("apps:safari".into()),
        Value::String("snippets:7".into()),
    ]);
    let portable = translate_value_outgoing(&local_pins, ItemRefs::ListValues, &map_a);
    assert_eq!(
        portable,
        Value::Array(vec![
            Value::String("apps:safari".into()),
            Value::String("snippets:@0123456789abcdef0123456789abcdef".into()),
        ])
    );
    let on_b = translate_value_incoming(&portable, ItemRefs::ListValues, &map_b).unwrap();
    assert_eq!(
        on_b,
        Value::Array(vec![
            Value::String("apps:safari".into()),
            Value::String("snippets:42".into()),
        ])
    );

    let empty_map = RecordIdMap::default();
    assert_eq!(
        translate_value_incoming(&portable, ItemRefs::ListValues, &empty_map),
        None
    );
}

#[test]
fn unknown_json_members_and_other_os_open_with_survive_roundtrip() {
    let incoming = r#"{"name":"GH","link":"https://github.com/{query}","tags":["dev"],"open_with":{"windows":"win.app","macos":"com.apple.Safari"},"future_flag":true}"#;
    let decoded = decode_quicklink(incoming).unwrap();
    assert_eq!(
        decoded.open_with.get("windows").map(String::as_str),
        Some("win.app")
    );
    assert!(decoded.extra.contains_key("future_flag"));

    let (this_os, this_app, other_os, other_app) = if cfg!(target_os = "windows") {
        ("windows", "win.app", "macos", "com.apple.Safari")
    } else {
        ("macos", "com.apple.Safari", "windows", "win.app")
    };
    let mut preserved = std::collections::BTreeMap::new();
    preserved.insert(other_os.into(), other_app.into());
    let extra = serialize_extra(&decoded.extra, Some(&preserved));

    let reencoded = encode_quicklink("GH", "https://github.com/{query}", "dev", this_app, &extra);
    let roundtrip = decode_quicklink(&reencoded).unwrap();
    assert_eq!(
        roundtrip.open_with.get(other_os).map(String::as_str),
        Some(other_app)
    );
    assert_eq!(
        roundtrip.open_with.get(this_os).map(String::as_str),
        Some(this_app)
    );
    assert_eq!(
        roundtrip.extra.get("future_flag"),
        Some(&serde_json::Value::Bool(true))
    );
}

#[test]
fn sync_off_costs_nothing_and_writes_no_pending_marks() {
    let h = SyncHarness::new("sync-off", 1);
    assert!(!h.local.shared.is_enabled());
    let reader = h.local.open_reader().unwrap();
    assert_eq!(reader.load_sync_pending().unwrap().len(), 0);
}

#[test]
fn never_settings_are_never_synced() {
    let h = SyncHarness::new("sync-never", 2);
    for schema in h.local.settings.schemas() {
        for desc in schema.settings {
            let path = format!("{}.{}", schema.section, desc.key);
            if matches!(
                path.as_str(),
                "core.developer_mode"
                    | "cloud.origin"
                    | "network.proxy"
                    | "sync.enabled"
                    | "sync.settings"
                    | "sync.snippets"
                    | "sync.quicklinks"
                    | "sync.plugins"
            ) {
                assert_eq!(desc.sync, SyncRule::Never, "{path} must be SyncRule::Never");
            }
            if matches!(
                path.as_str(),
                "ui.theme" | "ui.accent" | "ui.window_size" | "emoji.skin_tone"
            ) {
                assert_eq!(desc.sync, SyncRule::PLAIN, "{path} must be SyncRule::PLAIN");
            }
        }
    }
}

#[test]
fn first_sync_merges_snippets_deduplicates_and_keeps_account_settings() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-ref-1")));
    let remote_sid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    {
        let mut st = server.lock().unwrap();
        st.put_item(
            &setting_item_key("ui", "appearance"),
            1_700_000_010,
            Some(encode_setting("\"dark\"", "{}")),
        );
        st.put_item(
            &snippet_item_key(remote_sid),
            1_700_000_010,
            Some(encode_snippet("Sig", ";sig", "Best regards", "", "{}")),
        );
    }

    let h = SyncHarness::new("sync-first-merge", 3);
    h.local.settings.set("ui.appearance", "\"light\"").unwrap();
    // Add a duplicate snippet with a different local sync_id and a unique local snippet.
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .add("Sig", ";sig", "Best regards", [], |ops| h.local.commit(ops))
        .unwrap();
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .add("LocalOnly", ";loc", "hello", [], |ops| h.local.commit(ops))
        .unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let out = run_cycle(&h.local, &tr, &origin(), "tok", "test");
    assert!(!out.unauthorized);
    assert!(!out.disabled_sync);

    // Account setting wins locally, and local differing setting became a conflict copy.
    assert_eq!(h.local.settings.get("ui.appearance").unwrap(), "\"dark\"");
    assert_eq!(server.lock().unwrap().conflict_count(), 1);

    // Snippets are union without duplicating "Sig".
    let rows = h.local.snippets.as_ref().unwrap().sync_rows();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .any(|r| r.name == "Sig" && r.sync_id.as_deref() == Some(remote_sid))
    );
    assert!(rows.iter().any(|r| r.name == "LocalOnly"));

    // Fetch conflicts and restore the losing setting ("light").
    let cf = run_conflicts_fetch(&h.local, &tr, &origin(), "tok");
    assert!(!cf.unauthorized);
    let conflicts = h.local.shared.conflicts();
    assert_eq!(conflicts.len(), 1);
    let cid = conflicts[0].id;
    run_conflict_resolve(
        &h.local,
        &tr,
        &origin(),
        "tok",
        cid,
        SyncConflictAction::Restore,
    );
    assert_eq!(h.local.settings.get("ui.appearance").unwrap(), "\"light\"");
    assert!(h.local.shared.conflicts().is_empty());
}

#[test]
fn storage_full_pauses_sync_and_keeps_local_data_untouched() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-ref-full")));
    server.lock().unwrap().items_limit = 0;

    let h = SyncHarness::new("sync-full", 4);
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .add("KeepMe", ";keep", "local text", [], |ops| {
            h.local.commit(ops)
        })
        .unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "test");
    let snap = h.local.shared.snapshot();
    assert_eq!(snap.state, SyncState::Paused);
    assert_eq!(snap.reason, SyncReason::StorageFull);
    // Local snippet is completely untouched.
    assert_eq!(h.local.snippets.as_ref().unwrap().list().len(), 1);
}

#[test]
fn rate_limited_429_pauses_with_retry_after() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-ref-429")));
    server.lock().unwrap().rate_limit_retry_after = Some(45);

    let h = SyncHarness::new("sync-429", 5);
    h.local.settings.set("ui.appearance", "\"dark\"").unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let out = run_cycle(&h.local, &tr, &origin(), "tok", "test");
    assert!(out.retry_not_before.is_some());
    assert_eq!(h.local.shared.snapshot().state, SyncState::Paused);
    assert_eq!(h.local.shared.snapshot().reason, SyncReason::RateLimited);
}

#[test]
fn erase_and_generation_change_disable_sync_and_keep_local_data() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-ref-erase")));
    let h = SyncHarness::new("sync-erase", 6);
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .add("Stay", ";stay", "local", [], |ops| h.local.commit(ops))
        .unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "test");
    assert_eq!(h.local.shared.snapshot().state, SyncState::Idle);

    let out = run_erase(&h.local, &tr, &origin(), "tok");
    assert!(out.disabled_sync);
    assert_eq!(h.local.settings.get("sync.enabled").unwrap(), "false");
    assert_eq!(h.local.shared.snapshot().reason, SyncReason::Erased);
    assert_eq!(h.local.snippets.as_ref().unwrap().list().len(), 1);
    assert_eq!(server.lock().unwrap().generation, 2);
}

#[test]
fn account_switch_resets_and_disables_sync() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-A")));
    let h = SyncHarness::new("sync-switch", 7);
    h.enable_sync();
    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "test");
    assert_eq!(h.local.shared.snapshot().state, SyncState::Idle);

    server.lock().unwrap().account_ref = "acct-B".into();
    let out = run_cycle(&h.local, &tr, &origin(), "tok", "test");
    assert!(out.disabled_sync);
    assert_eq!(
        h.local.shared.snapshot().reason,
        SyncReason::AccountSwitched
    );
    assert_eq!(h.local.settings.get("sync.enabled").unwrap(), "false");
}

#[test]
fn no_secret_reaches_debug_for_sync_types() {
    let entry = SyncConflictEntry {
        id: 1,
        item_key: "snippet/0123456789abcdef0123456789abcdef".into(),
        kind: ItemKind::Snippet,
        title: "CANARY_TITLE_SECRET".into(),
        preview: "CANARY_PREVIEW_SECRET".into(),
        changed_at: 100,
        lost_at: 200,
        kept_until: 300,
        current_deleted: false,
        raw_value: "CANARY_RAW_VALUE_SECRET".into(),
    };
    let dbg = format!("{entry:?}");
    assert!(!dbg.contains("CANARY_TITLE_SECRET"));
    assert!(!dbg.contains("CANARY_PREVIEW_SECRET"));
    assert!(!dbg.contains("CANARY_RAW_VALUE_SECRET"));

    let random = RandomStream::new([9u8; 32]);
    let id = next_record_id(&random);
    assert_eq!(id.len(), 32);
    let encoded = encode_snippet("n", ";k", "t", "tag1\ntag2", "{}");
    let decoded = decode_snippet(&encoded).unwrap();
    assert_eq!(decoded.tags, vec!["tag1", "tag2"]);
}

struct OfferTestPlugin;

static OFFER_TEST_SCHEMA: crate::settings::Schema = crate::settings::Schema {
    section: "offer_test",
    check: None,
    settings: &[crate::settings::SettingDescriptor {
        key: "enabled",
        kind: crate::abi::SettingKind::Bool,
        default: "false",
        doc: "Offer test switch.",
        check: None,
        sync: SyncRule::Offer,
    }],
};

struct NoopView;
impl crate::plugin::PluginView for NoopView {
    fn search<'v>(&'v self, _q: &mut flash_search::Query<'_>, _out: &mut flash_search::Sink<'v>) {}
    fn row<'a>(
        &'a self,
        _hit: &flash_search::Hit<'_>,
        _input: &crate::plugin::RowInput<'a>,
        _scratch: &'a mut crate::plugin::RowScratch,
    ) -> Option<crate::plugin::Row<'a>> {
        None
    }
}

impl crate::plugin::Plugin for OfferTestPlugin {
    fn id(&self) -> u16 {
        99
    }
    fn name(&self) -> &'static str {
        "offer_test"
    }
    fn view(&self) -> Arc<dyn crate::plugin::PluginView> {
        Arc::new(NoopView)
    }
    fn activate(
        &self,
        _stable_id: &str,
        _arg: &str,
        _pick: crate::abi::Pick,
    ) -> Result<crate::action::Action, crate::error::Error> {
        Ok(crate::action::Action::None)
    }
    fn settings(&self) -> Option<&'static crate::settings::Schema> {
        Some(&OFFER_TEST_SCHEMA)
    }
}

#[test]
fn push_does_not_advance_cursor_past_concurrent_remote_revision() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-cursor-push")));
    let h = SyncHarness::new("sync-cursor-push", 11);
    h.enable_sync();
    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "first");

    // Simulate another device writing revision 1 while this device has a pending local edit.
    let remote_key = snippet_item_key("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let remote_val = encode_snippet("FromOther", ";oth", "remote body", "", "{}");
    server
        .lock()
        .unwrap()
        .put_item(&remote_key, 1_700_000_010, Some(remote_val));

    // Local device writes a setting and marks it pending; pushing assigns revision 2.
    h.local.settings.set("ui.appearance", "\"dark\"").unwrap();
    h.local
        .commit(vec![flash_store::WriteOp::SyncPendingMark {
            item_key: setting_item_key("ui", "appearance"),
            changed_at: 1_700_000_020,
        }])
        .unwrap();

    // Steady cycle pushes rev 2, then pulls from old cursor (0), so rev 1 is NOT skipped.
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "steady");
    let snippets = h.local.snippets.as_ref().unwrap().list();
    assert_eq!(snippets.len(), 1);
    assert_eq!(snippets[0].keyword, ";oth");
}

#[test]
fn multi_page_pull_advances_cursor_by_page_max_until_done() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-multipage")));
    {
        let mut s = server.lock().unwrap();
        s.pull_page_limit = Some(1);
        for (i, sid) in [
            "11111111111111111111111111111111",
            "22222222222222222222222222222222",
            "33333333333333333333333333333333",
        ]
        .iter()
        .enumerate()
        {
            let val = encode_snippet(&format!("S{i}"), &format!(";s{i}"), "body", "", "{}");
            s.put_item(
                &snippet_item_key(sid),
                1_700_000_001 + i64::try_from(i).unwrap(),
                Some(val),
            );
        }
    }

    let h = SyncHarness::new("sync-multipage", 12);
    h.enable_sync();
    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "first");
    assert_eq!(h.local.snippets.as_ref().unwrap().list().len(), 3);

    // Steady-state multi-page pull with 2 more items.
    {
        let mut s = server.lock().unwrap();
        for (i, sid) in [
            "44444444444444444444444444444444",
            "55555555555555555555555555555555",
        ]
        .iter()
        .enumerate()
        {
            let val = encode_snippet(&format!("M{i}"), &format!(";m{i}"), "body", "", "{}");
            s.put_item(
                &snippet_item_key(sid),
                1_700_000_020 + i64::try_from(i).unwrap(),
                Some(val),
            );
        }
    }
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "steady");
    assert_eq!(h.local.snippets.as_ref().unwrap().list().len(), 5);
    let state = h
        .local
        .open_reader()
        .unwrap()
        .load_sync_state()
        .unwrap()
        .unwrap();
    assert_eq!(state.cursor, 5);
}

#[test]
fn unaccepted_offer_setting_never_pushes_tombstone() {
    let dir = temp_dir("sync-offer-no-tombstone");
    let db_dir = crate::core::db_dir(&dir);
    std::fs::create_dir_all(&db_dir).unwrap();
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let opened = flash_store::open(
        &db_dir,
        flash_store::CivilDate {
            year: 2026,
            month: 12,
            day: 5,
        },
    )
    .unwrap();
    let search = Shared::new();
    let (writer_handle, _join) =
        writer::spawn(opened.writer, Arc::clone(&search), 1, dir.clone()).unwrap();
    let shortcuts = Arc::new(Shortcuts::new());
    let plugins: Arc<[Arc<dyn crate::plugin::Plugin>]> = Arc::from(vec![
        Arc::new(OfferTestPlugin) as Arc<dyn crate::plugin::Plugin>
    ]);
    let root_rules = Arc::new(RootRulesHolder::new(Arc::clone(&plugins), 1));
    let dangling = Arc::new(Dangling::new(&plugins, &shortcuts, &search));
    let settings = Arc::new(
        SettingsService::start(SettingsStart {
            dir: &dir,
            plugins,
            shared: Arc::clone(&search),
            developer_mode: None,
            shortcuts: Arc::clone(&shortcuts),
            dangling: Arc::clone(&dangling),
            root_rules,
            core_id: 1,
        })
        .unwrap(),
    );
    settings.set("sync.enabled", "true").unwrap();
    let shared = Arc::new(SyncShared::new(settings.sync_settings()));
    let local = SyncLocal {
        db_dir,
        writer: Arc::new(writer_handle),
        settings,
        snippets: None,
        quicklinks: None,
        notes: None,
        shortcuts,
        dangling,
        search,
        random: Arc::new(RandomStream::new([13u8; 32])),
        clock,
        shared,
        host: None,
    };

    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-offer")));
    let offer_key = setting_item_key("offer_test", "enabled");
    server.lock().unwrap().put_item(
        &offer_key,
        1_700_000_000,
        Some(encode_setting("true", "{}")),
    );

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&local, &tr, &origin(), "tok", "first");
    // Offer stays false locally.
    assert_eq!(local.settings.get("offer_test.enabled").unwrap(), "false");

    // Reconcile and run another cycle: server's offer_test.enabled must remain live `true`.
    let mut ws = SyncWorkerState::default();
    let _ = ws.on_settings_changed(&local);
    let _ = run_cycle(&local, &tr, &origin(), "tok", "steady");
    let guard = server.lock().unwrap();
    let (_, deleted, val) = guard.get_item(&offer_key).unwrap();
    assert!(!deleted);
    assert!(val.unwrap().contains("true"));
}

#[test]
fn failed_push_preserves_error_state_and_does_not_mark_first_sync_merged() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-err")));
    server.lock().unwrap().force_push_500 = true;

    let h = SyncHarness::new("sync-fail-push", 14);
    h.local.settings.set("ui.appearance", "\"dark\"").unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let out = run_cycle(&h.local, &tr, &origin(), "tok", "first");
    assert!(out.failed);
    let snap = h.local.shared.snapshot();
    assert_eq!(snap.state, SyncState::Error);
    assert_eq!(snap.reason, SyncReason::Server);
    assert_eq!(snap.last_synced_at, 0);
    // First sync must NOT be marked merged when its merge push failed.
    let state = h.local.open_reader().unwrap().load_sync_state().unwrap();
    assert!(state.is_none() || !state.unwrap().is_merged);
}

#[test]
fn on_signed_out_clears_conflicts_timers_and_sets_reason() {
    let h = SyncHarness::new("sync-signout-clear", 15);
    h.local.shared.store_conflicts(vec![SyncConflictEntry {
        id: 1,
        item_key: snippet_item_key("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        kind: ItemKind::Snippet,
        title: "t".into(),
        preview: "p".into(),
        changed_at: 1,
        lost_at: 2,
        kept_until: 3,
        current_deleted: false,
        raw_value: "{}".into(),
    }]);
    let mut ws = SyncWorkerState::default();
    ws.note_marked(1_700_000_000);
    assert!(ws.push_deadline().is_some());

    ws.on_signed_out(&h.local, SyncReason::SessionEnded, 0);
    assert!(ws.push_deadline().is_none());
    assert!(h.local.shared.conflicts().is_empty());
    let snap = h.local.shared.snapshot();
    assert_eq!(snap.state, SyncState::Off);
    assert_eq!(snap.reason, SyncReason::SessionEnded);
}

#[test]
fn reenabling_category_reconciles_local_and_triggers_full_resync() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-cat-reenable")));
    let h = SyncHarness::new("sync-cat-reenable", 16);
    h.local.settings.set("sync.snippets", "false").unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let mut ws = SyncWorkerState::default();
    let _ = ws.on_settings_changed(&h.local);
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "first");

    // While snippets category is off, server gets a snippet and local adds a snippet.
    let remote_key = snippet_item_key("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    server.lock().unwrap().put_item(
        &remote_key,
        1_700_000_010,
        Some(encode_snippet("Remote", ";rem", "from server", "", "{}")),
    );
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .add("Local", ";loc", "from local", [], |ops| h.local.commit(ops))
        .unwrap();
    // Steady cycle advances cursor past remote snippet while snippets is disabled.
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "steady-off");
    assert_eq!(h.local.snippets.as_ref().unwrap().list().len(), 1);

    // Turning sync.snippets back on reconciles local snippet and returns CycleResync.
    h.local.settings.set("sync.snippets", "true").unwrap();
    let op = ws.on_settings_changed(&h.local);
    assert!(matches!(op, Some(SyncWorkerOp::CycleResync(_))));

    let _ = run_cycle_resync(&h.local, &tr, &origin(), "tok", "category_reenabled");
    let keywords: Vec<String> = h
        .local
        .snippets
        .as_ref()
        .unwrap()
        .list()
        .into_iter()
        .map(|s| s.keyword)
        .collect();
    assert!(keywords.contains(&";rem".to_owned()));
    assert!(keywords.contains(&";loc".to_owned()));
}

#[test]
fn oversized_item_updates_too_large_count_in_snapshot() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-toolarge")));
    let h = SyncHarness::new("sync-toolarge", 17);
    // Backslashes escape to two bytes in JSON, so 40 KiB of text passes local snippet validation
    // while exceeding the 64 KiB encoded sync item cap.
    let huge = "\\".repeat(40_000);
    let id = h
        .local
        .snippets
        .as_ref()
        .unwrap()
        .add("Huge", ";huge", &huge, [], |ops| h.local.commit(ops))
        .unwrap();
    h.enable_sync();

    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "first");
    assert_eq!(h.local.shared.snapshot().too_large_count, 1);

    // Shrink below cap and sync again: too_large_count drops to 0.
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .update(id, "Huge", ";huge", "small", |ops| h.local.commit(ops))
        .unwrap();
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "steady");
    assert_eq!(h.local.shared.snapshot().too_large_count, 0);
}

#[test]
fn restore_conflict_respects_disabled_category_and_kept_push() {
    let server = Arc::new(Mutex::new(FakeSyncServerState::new("acct-restore-guard")));
    let sid = "cccccccccccccccccccccccccccccccc";
    let key = snippet_item_key(sid);
    let v_server = encode_snippet("Server", ";srv", "server body", "", "{}");
    let v_local = encode_snippet("Local", ";srv", "local body", "", "{}");
    server
        .lock()
        .unwrap()
        .put_item(&key, 1_700_000_100, Some(v_server));

    let h = SyncHarness::new("sync-restore-guard", 18);
    h.enable_sync();
    let tr = FakeSyncTransport::new(Arc::clone(&server));
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "first");

    // Another device advances the server head to rev 2 while local still has base_revision = 1,
    // so pushing an older local edit creates a conflict copy on the server.
    let v_server_2 = encode_snippet("Server2", ";srv", "server body 2", "", "{}");
    server
        .lock()
        .unwrap()
        .put_item(&key, 1_700_000_200, Some(v_server_2));
    h.local
        .snippets
        .as_ref()
        .unwrap()
        .update(1, "Local", ";srv", "local body", |ops| h.local.commit(ops))
        .unwrap();
    h.local
        .commit(vec![flash_store::WriteOp::SyncPendingMark {
            item_key: key.clone(),
            changed_at: 1_700_000_050,
        }])
        .unwrap();
    let _ = run_cycle(&h.local, &tr, &origin(), "tok", "make-conflict");
    let _ = run_conflicts_fetch(&h.local, &tr, &origin(), "tok");
    let cid = h.local.shared.conflicts()[0].id;

    // 1. Disabled category: restore must not delete the conflict.
    h.local.settings.set("sync.snippets", "false").unwrap();
    let _ = run_conflict_resolve(
        &h.local,
        &tr,
        &origin(),
        "tok",
        cid,
        SyncConflictAction::Restore,
    );
    assert_eq!(server.lock().unwrap().delete_conflict_count, 0);
    assert_eq!(server.lock().unwrap().conflict_count(), 1);

    // 2. Re-enable category, but server gets a newer differing head (changed_at > now_s) so
    // restore push returns `Kept`: restore must NOT delete the conflict.
    h.local.settings.set("sync.snippets", "true").unwrap();
    let v_server_3 = encode_snippet("Server3", ";srv", "server body 3", "", "{}");
    server
        .lock()
        .unwrap()
        .put_item(&key, 1_700_000_500, Some(v_server_3));
    let _ = v_local;
    let _ = run_conflict_resolve(
        &h.local,
        &tr,
        &origin(),
        "tok",
        cid,
        SyncConflictAction::Restore,
    );
    assert_eq!(server.lock().unwrap().delete_conflict_count, 0);
}

#[test]
fn duplicate_seeded_quicklink_names_get_unique_sync_ids() {
    let h = SyncHarness::new("sync-dup-seed-ql", 19);
    let ql = h.local.quicklinks.as_ref().unwrap();
    // Insert two quicklinks named "Google" with no sync_id via direct store rows + reload, or
    // via add without sync random set.
    let dir = temp_dir("sync-dup-seed-ql-2");
    let db_dir = crate::core::db_dir(&dir);
    std::fs::create_dir_all(&db_dir).unwrap();
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let opened = flash_store::open(
        &db_dir,
        flash_store::CivilDate {
            year: 2026,
            month: 12,
            day: 5,
        },
    )
    .unwrap();
    let search = Shared::new();
    let (writer_handle, _join) =
        writer::spawn(opened.writer, Arc::clone(&search), 1, dir.clone()).unwrap();
    let shortcuts = Arc::new(Shortcuts::new());
    let quicklinks = Arc::new(QuicklinksPlugin::new());
    // Add two quicklinks both named "Google" BEFORE sync random is attached (so sync_id is None).
    quicklinks
        .add("Google", "https://google.com/search?q={q}", [], |ops| {
            writer_handle.commit(ops)
        })
        .unwrap();
    quicklinks
        .add("Google", "https://google.com/maps?q={q}", [], |ops| {
            writer_handle.commit(ops)
        })
        .unwrap();
    let plugins: Arc<[Arc<dyn crate::plugin::Plugin>]> = Arc::from(vec![
        Arc::clone(&quicklinks) as Arc<dyn crate::plugin::Plugin>
    ]);
    let root_rules = Arc::new(RootRulesHolder::new(Arc::clone(&plugins), 1));
    let dangling = Arc::new(Dangling::new(&plugins, &shortcuts, &search));
    let settings = Arc::new(
        SettingsService::start(SettingsStart {
            dir: &dir,
            plugins,
            shared: Arc::clone(&search),
            developer_mode: None,
            shortcuts: Arc::clone(&shortcuts),
            dangling: Arc::clone(&dangling),
            root_rules,
            core_id: 1,
        })
        .unwrap(),
    );
    let shared = Arc::new(SyncShared::new(settings.sync_settings()));
    let local = SyncLocal {
        db_dir,
        writer: Arc::new(writer_handle),
        settings,
        snippets: None,
        quicklinks: Some(Arc::clone(&quicklinks)),
        notes: None,
        shortcuts,
        dangling,
        search,
        random: Arc::new(RandomStream::new([19u8; 32])),
        clock,
        shared,
        host: None,
    };
    let _ = ql;

    ensure_record_ids(&local).unwrap();
    let rows = quicklinks.sync_rows();
    assert_eq!(rows.len(), 2);
    let id0 = rows[0].sync_id.as_deref().unwrap();
    let id1 = rows[1].sync_id.as_deref().unwrap();
    assert_eq!(id0, seed_quicklink_id("Google"));
    assert_ne!(id0, id1);
    assert_eq!(id1.len(), 32);
}
