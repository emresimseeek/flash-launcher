//! Unit tests for M4 personal-data & utility capability bridges (`data_caps.rs`) and review lines.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use flash_plugin_capabilities::system::{HandleTable, SystemCapContext};
use flash_plugin_protocol::capability::{CapMethod, ChannelKind};
use flash_plugin_protocol::manifest::{DataPermission, Manifest, Permissions, Runtime};
use flash_plugin_protocol::message::{Os, error_code};

use super::data_caps::{DATA_WRITES_MAX_PER_MIN, DataCapsRefs, DataWriteBudget, call_data_cap};
use super::host_rpc::PluginHostRpc;
use super::review::{ReviewMode, review_folder};
use crate::abi::{REVIEW_FLAG_ADDED, REVIEW_FLAG_REMOVED, REVIEW_FLAG_WARNING};
use crate::clock::CoreClock;
use crate::dangling::Dangling;
use crate::plugin::Plugin;
use crate::plugins::calculator::{CalculatorPlugin, DecimalSeparator};
use crate::plugins::quicklinks::QuicklinksPlugin;
use crate::plugins::snippets::SnippetsPlugin;
use crate::plugins::timers::state::TimerState;
use crate::root::RootRulesHolder;
use crate::search::Shared;
use crate::settings::{SettingsService, SettingsStart};
use crate::shortcuts::Shortcuts;

static NEXT_TEST_DIR: AtomicUsize = AtomicUsize::new(1);

pub(super) fn make_test_refs(clock: Arc<CoreClock>, sync_marks: &Arc<AtomicUsize>) -> DataCapsRefs {
    let seq = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flash-m4-test-{}-{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let plugins: Arc<[Arc<dyn Plugin>]> = Arc::from(Vec::<Arc<dyn Plugin>>::new());
    let search = Shared::new();
    let shortcuts = Arc::new(Shortcuts::new());
    let dangling = Arc::new(Dangling::new(&plugins, &shortcuts, &search));
    let root_rules = Arc::new(RootRulesHolder::new(Arc::clone(&plugins), 1));
    let settings = Arc::new(
        SettingsService::start(SettingsStart {
            dir: &dir,
            plugins: Arc::clone(&plugins),
            shared: Arc::clone(&search),
            developer_mode: None,
            shortcuts: Arc::clone(&shortcuts),
            dangling: Arc::clone(&dangling),
            root_rules,
            core_id: 1,
        })
        .expect("settings start"),
    );
    let quicklinks = Arc::new(QuicklinksPlugin::new());
    let snippets = Arc::new(SnippetsPlugin::new());
    let timers = Arc::new(TimerState::new(Arc::clone(&clock)));
    let calculator = Arc::new(CalculatorPlugin::with_clock(
        DecimalSeparator::Dot,
        Arc::clone(&clock),
    ));
    let marks_q = Arc::clone(sync_marks);
    let marks_s = Arc::clone(sync_marks);
    DataCapsRefs {
        clock: Arc::clone(&clock),
        search,
        settings,
        shortcuts,
        dangling,
        notes: None,
        quicklinks: Some(quicklinks),
        snippets: Some(snippets),
        timers: Some(timers),
        calendar: None,
        projects: None,
        git_repos: None,
        rates: None,
        calculator: Some(calculator),
        commit_quicklink_ops: Some(Arc::new(move |_ops, _sid| {
            marks_q.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })),
        commit_snippet_ops: Some(Arc::new(move |_ops, _sid| {
            marks_s.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })),
        write_budget: DataWriteBudget::new(clock),
    }
}

fn make_ctx<'a>(
    handles: &'a Arc<HandleTable>,
    dir: &'a std::path::PathBuf,
) -> SystemCapContext<'a> {
    SystemCapContext {
        plugin_id: "me/m4",
        channel: ChannelKind::Box,
        data_dir: dir,
        handles,
        can_launch_external: false,
    }
}

#[test]
fn write_budget_caps_at_60_per_minute_and_recovers_after_window() {
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let budget = DataWriteBudget::new(Arc::clone(&clock));
    for _ in 0..DATA_WRITES_MAX_PER_MIN {
        assert!(budget.check_and_record("me/writer").is_ok());
    }
    let err = budget
        .check_and_record("me/writer")
        .expect_err("61st write must hit quota");
    assert_eq!(err.code, error_code::QUOTA);

    // Another plugin has its own independent bucket.
    assert!(budget.check_and_record("me/other").is_ok());

    // Advance 60 seconds: window slides clean.
    clock.set_fake(1_700_000_060_001);
    assert!(budget.check_and_record("me/writer").is_ok());
}

#[test]
fn util_qr_calc_and_rates_work_offline_without_leaking_keys() {
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let marks = Arc::new(AtomicUsize::new(0));
    let refs = make_test_refs(Arc::clone(&clock), &marks);
    let rpc = PluginHostRpc::new(Arc::clone(&refs.search), Arc::clone(&clock));
    let handles = Arc::new(HandleTable::new());
    let dir = std::env::temp_dir();
    let ctx = make_ctx(&handles, &dir);

    let qr_val = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::UtilQr,
        Some(r#"{"text":"https://flash.app"}"#),
    )
    .expect("util.qr");
    assert!(qr_val["size"].as_u64().unwrap_or(0) >= 21);
    assert!(qr_val["svg"].as_str().unwrap_or("").starts_with("<svg "));

    let calc_val = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::UtilCalc,
        Some(r#"{"expr":"21 * 2"}"#),
    )
    .expect("util.calc");
    assert_eq!(calc_val["shown"], "42");
    assert_eq!(calc_val["copy"], "42");

    let rate_same = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::UtilRates,
        Some(r#"{"from":"USD","to":"USD"}"#),
    )
    .expect("util.rates identity");
    assert_eq!(rate_same["rate"], 1.0);
    assert_eq!(rate_same["source"], "identity");

    let rate_missing = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::UtilRates,
        Some(r#"{"from":"USD","to":"EUR"}"#),
    )
    .expect("util.rates uncached");
    assert!(rate_missing["rate"].is_null());
    assert_eq!(rate_missing["source"], "unavailable");
}

#[test]
fn disabled_calendar_reminders_and_contacts_are_denied_without_tcc() {
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let marks = Arc::new(AtomicUsize::new(0));
    let refs = make_test_refs(Arc::clone(&clock), &marks);
    let rpc = PluginHostRpc::new(Arc::clone(&refs.search), Arc::clone(&clock));
    let handles = Arc::new(HandleTable::new());
    let dir = std::env::temp_dir();
    let ctx = make_ctx(&handles, &dir);

    for method in [
        CapMethod::CalendarList,
        CapMethod::CalendarEvents,
        CapMethod::RemindersList,
        CapMethod::ContactsSearch,
    ] {
        let err = call_data_cap(&refs, &rpc, &ctx, method, Some("{}"))
            .expect_err("disabled personal integration must deny");
        assert_eq!(err.code, error_code::DENIED, "method={method:?}");
    }
}

#[test]
fn quicklinks_snippets_and_timers_mutations_commit_and_post_notice() {
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let marks = Arc::new(AtomicUsize::new(0));
    let refs = make_test_refs(Arc::clone(&clock), &marks);
    let rpc = PluginHostRpc::new(Arc::clone(&refs.search), Arc::clone(&clock));
    let handles = Arc::new(HandleTable::new());
    let dir = std::env::temp_dir();
    let ctx = make_ctx(&handles, &dir);

    let ql = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::QuicklinksAdd,
        Some(r#"{"name":"Docs","urlTemplate":"https://example.com/{query}"}"#),
    )
    .expect("quicklinks.add");
    assert_eq!(ql["id"], 1);
    assert_eq!(marks.load(Ordering::Relaxed), 1);

    let sn = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::SnippetsAdd,
        Some(r#"{"name":"Sig","keyword":";sig","text":"Best"}"#),
    )
    .expect("snippets.add");
    assert_eq!(sn["id"], 1);
    assert_eq!(marks.load(Ordering::Relaxed), 2);

    let tm = call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::TimersStart,
        Some(r#"{"durationMs":60000,"label":"Tea"}"#),
    )
    .expect("timers.start");
    let tid = tm["id"].as_str().expect("timer id").to_owned();
    assert_ne!(tid, "");

    let listed =
        call_data_cap(&refs, &rpc, &ctx, CapMethod::TimersList, None).expect("timers.list");
    assert_eq!(listed["timers"].as_array().map(Vec::len), Some(1));

    call_data_cap(
        &refs,
        &rpc,
        &ctx,
        CapMethod::TimersEdit,
        Some(&format!(r#"{{"id":"{tid}","action":"stop"}}"#)),
    )
    .expect("timers.edit stop");
}

#[test]
fn review_highlights_mutating_data_permissions_with_warning_and_diffs() {
    let dir = std::env::temp_dir().join(format!("flash-m4-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(
        dir.join("main.mjs"),
        "export default { query() { return []; } };\n",
    )
    .expect("write main");

    let manifest = Manifest {
        id: "me/data-demo".to_owned(),
        name: "Data Demo".to_owned(),
        version: "1.0.0".to_owned(),
        description: "Demo".to_owned(),
        author: "Me".to_owned(),
        api: "1.0".to_owned(),
        platforms: None,
        keyword: None,
        icon: None,
        runtime: Some(Runtime::Node),
        main: Some("main.mjs".to_owned()),
        exec: None,
        menu_bar: None,
        oauth: None,
        instant: false,
        window: None,
        commands: Vec::new(),
        permissions: Some(Permissions {
            network: Vec::new(),
            local_network: None,
            system: Vec::new(),
            data: vec![DataPermission::NotesRead, DataPermission::NotesWrite],
            files: Vec::new(),
            input: Vec::new(),
            measure: false,
        }),
        settings: Vec::new(),
    };
    std::fs::write(
        dir.join("plugin.json"),
        serde_json::to_string_pretty(&manifest).expect("json"),
    )
    .expect("write manifest");

    let first = review_folder(&dir, Os::Macos, None, None, ReviewMode::Install).expect("review");
    let read_part = first
        .parts
        .iter()
        .find(|p| p.label == "Data" && p.text.contains("Read your Flash notes"))
        .expect("notes:read line");
    assert_eq!(read_part.flags & REVIEW_FLAG_WARNING, 0);
    let write_part = first
        .parts
        .iter()
        .find(|p| p.label == "Data" && p.text.contains("Create, edit, and delete your Flash notes"))
        .expect("notes:write line");
    assert_ne!(write_part.flags & REVIEW_FLAG_WARNING, 0);

    // Update manifest: drop NotesWrite, add ContactsRead -> diff shows ADDED + WARNING & REMOVED.
    let mut updated = manifest;
    updated.permissions.as_mut().expect("perms").data =
        vec![DataPermission::NotesRead, DataPermission::ContactsRead];
    std::fs::write(
        dir.join("plugin.json"),
        serde_json::to_string_pretty(&updated).expect("json"),
    )
    .expect("write updated manifest");

    let diff = review_folder(
        &dir,
        Os::Macos,
        Some(&first.approval_record),
        None,
        ReviewMode::ApproveChanges,
    )
    .expect("diff review");
    assert!(diff.parts.iter().any(|p| p.label == "Data"
        && p.text.contains("Search your OS contacts (added)")
        && (p.flags & REVIEW_FLAG_ADDED) != 0
        && (p.flags & REVIEW_FLAG_WARNING) != 0));
    assert!(diff.parts.iter().any(|p| p.label == "Data"
        && p.text.contains("(removed)")
        && (p.flags & REVIEW_FLAG_REMOVED) != 0));

    let _ = std::fs::remove_dir_all(&dir);
}
