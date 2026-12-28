//! Installed local plugins through the core, over a fake host.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use flash_plugin_host::HostState;
use flash_plugin_host::manifest_io::ManifestProblem;
use flash_plugin_protocol::manifest::Manifest;

use super::test_support::{
    Call, GatedManifests, fixture, fixture_with, manifest, path_str, plugin_folder,
};
use super::wiring::{DiskManifests, ManifestSource};
use crate::abi::{Pick, PluginState, Scope};
use crate::action::Action;
use crate::error::ErrorKind;
use crate::test_support::events::Got;

const READY: u32 = PluginState::Ready as u32;
const OFF: u32 = PluginState::Off as u32;

fn rows3() -> &'static str {
    if cfg!(windows) {
        r#"[{"id":"r1","title":"zeta","actions":[{"kind":"copyText","title":"Copy","text":"one"},{"kind":"pasteText","title":"Paste","text":"two"},{"kind":"openUrl","title":"Open","url":"https://example.com"},{"kind":"openFile","title":"File","path":"C:\\tmp\\a"},{"kind":"revealFile","title":"Reveal","path":"C:\\tmp\\a"},{"kind":"setQuery","title":"Again","text":"q2"},{"kind":"run","title":"Star","id":"star","data":{"n":1},"destructive":true}]},{"id":"r2","title":"alpha"},{"id":"r3","title":"mid"}]"#
    } else {
        r#"[{"id":"r1","title":"zeta","actions":[{"kind":"copyText","title":"Copy","text":"one"},{"kind":"pasteText","title":"Paste","text":"two"},{"kind":"openUrl","title":"Open","url":"https://example.com"},{"kind":"openFile","title":"File","path":"/tmp/a"},{"kind":"revealFile","title":"Reveal","path":"/tmp/a"},{"kind":"setQuery","title":"Again","text":"q2"},{"kind":"run","title":"Star","id":"star","data":{"n":1},"destructive":true}]},{"id":"r2","title":"alpha"},{"id":"r3","title":"mid"}]"#
    }
}

#[test]
fn plugins_settings_follow_every_older_section() {
    let f = fixture("describe-order");
    let keys: Vec<String> = f
        .core
        .setting_descriptors()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let at = keys
        .iter()
        .position(|k| k == "plugins.local")
        .expect("plugins.local present");
    assert_eq!(
        &keys[at..at + 5],
        [
            "plugins.local",
            "plugins.disabled",
            "plugins.node",
            "plugins.scripts",
            "plugins.box"
        ]
    );
    let fb = keys
        .iter()
        .position(|k| k == "fallbacks.hidden")
        .expect("fallbacks.hidden present");
    assert_eq!(at, fb + 1);
}

#[test]
fn install_pins_the_hash_in_place_and_lists_the_plugin() {
    let f = fixture("install");
    std::fs::write(
        f.data.path().join("config.toml"),
        "# mine\n[plugins]\n# keep this\n",
    )
    .unwrap();
    let folder = f.install("uuid", "me/uuid", "uuid");
    let text = std::fs::read_to_string(f.data.path().join("config.toml")).unwrap();
    assert!(text.starts_with("# mine\n[plugins]\n"), "{text}");
    assert!(text.contains("# keep this\n"), "{text}");
    assert!(text.contains(path_str(&folder)), "{text}");
    assert!(text.contains("blake3:"), "{text}");
    assert_eq!(f.list(), [(READY, 0, "me/uuid".to_owned(), String::new())]);
    f.wait_got("PLUGINS_CHANGED", |g| matches!(g, Got::PluginsChanged));
}

#[test]
fn installing_again_pins_the_changed_contents() {
    let f = fixture("repin");
    let folder = f.install("uuid", "me/uuid", "uuid");
    let pin = || {
        let text = std::fs::read_to_string(f.data.path().join("config.toml")).unwrap();
        text.split("blake3:").nth(1).unwrap()[..64].to_owned()
    };
    let first = pin();
    std::fs::write(
        folder.join("main.mts"),
        "export default { changed: true };\n",
    )
    .unwrap();
    f.core.plugin_install(path_str(&folder)).unwrap();
    assert_ne!(pin(), first);
    assert_eq!(f.list().len(), 1, "one folder, pinned again");
}

#[test]
fn an_empty_pin_reads_changed_without_a_spawn() {
    let plugins = flash_testkit::Scratch::new("flash-core-plugin-folders", "empty-pin");
    let folder = plugin_folder(plugins.path(), "uuid", &manifest("me/uuid", "Uuid", "uuid"));
    let toml = format!("[plugins]\nlocal = {{ {:?} = \"\" }}\n", path_str(&folder));
    let f = fixture_with("empty-pin", &toml, Arc::new(super::wiring::DiskManifests));
    f.wait_list("CHANGED", |l| {
        l.first()
            .is_some_and(|r| r.0 == PluginState::Changed as u32)
    });
    assert!(
        !f.host
            .calls()
            .iter()
            .any(|c| matches!(c, Call::Installed(l) if !l.is_empty())),
        "a plugin never approved is never handed to the host"
    );
    let (root_gen, root_block, root_titles) = f.search("uuid", Scope::Root, "");
    assert_eq!(root_titles, ["Uuid"]);
    assert_eq!(
        f.core
            .activate(root_gen, root_block, 0, Pick::Primary)
            .unwrap(),
        Action::OpenPluginSettings("me/uuid".to_owned()),
        "activating a changed plugin from Root Search opens its review settings"
    );
    let (scope_gen, scope_block, scope_titles) = f.search("", Scope::Plugin, "me/uuid");
    assert_eq!(scope_titles, ["Review Changes for Uuid\u{2026}"]);
    assert_eq!(
        f.core
            .activate(scope_gen, scope_block, 0, Pick::Primary)
            .unwrap(),
        Action::OpenPluginSettings("me/uuid".to_owned()),
        "activating the interactive row in a changed plugin scope opens its review settings"
    );
}

#[test]
fn a_second_folder_with_an_installed_id_or_keyword_is_refused() {
    let f = fixture("duplicates");
    f.install("one", "me/one", "one");
    let same_id = plugin_folder(f.plugins.path(), "two", &manifest("me/one", "Two", "two"));
    let err = f.core.plugin_install(path_str(&same_id)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert!(err.to_string().contains("id"), "{err}");
    let same_kw = plugin_folder(
        f.plugins.path(),
        "three",
        &manifest("me/three", "Three", "One"),
    );
    let err = f.core.plugin_install(path_str(&same_kw)).unwrap_err();
    assert!(err.to_string().contains("keyword"), "{err}");
    assert!(
        !err.to_string().contains(path_str(&same_kw)),
        "never the path"
    );
}

#[test]
fn a_hand_written_duplicate_reads_duplicate_after_the_first() {
    let plugins = flash_testkit::Scratch::new("flash-core-plugin-folders", "dup-hand");
    let a = plugin_folder(plugins.path(), "a", &manifest("me/x", "A", "a"));
    let b = plugin_folder(plugins.path(), "b", &manifest("me/x", "B", "b"));
    let toml = format!(
        "[plugins]\nlocal = {{ {:?} = \"\", {:?} = \"\" }}\n",
        path_str(&a),
        path_str(&b)
    );
    let f = fixture_with("dup-hand", &toml, Arc::new(super::wiring::DiskManifests));
    f.wait_list("read", |l| {
        l.iter().all(|r| r.0 != PluginState::Loading as u32)
    });
    let states: Vec<u32> = f.list().iter().map(|r| r.0).collect();
    assert_eq!(
        states,
        [PluginState::Changed as u32, PluginState::Duplicate as u32]
    );
}

#[test]
fn a_missing_plugin_json_is_not_found_and_a_bad_one_names_the_field() {
    let f = fixture("bad-manifest");
    let empty = f.plugins.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let err = f.core.plugin_install(path_str(&empty)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
    let bad = plugin_folder(
        f.plugins.path(),
        "bad",
        r#"{"id":"Bad Id","name":"x","version":"1","api":"1.0","runtime":"node","main":"main.mts"}"#,
    );
    let err = f.core.plugin_install(path_str(&bad)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert!(err.to_string().contains("id"), "{err}");
    assert!(f.core.plugin_install("relative/folder").is_err());
}

#[test]
fn remove_deletes_the_data_folder_only_after_the_reap() {
    let f = fixture("remove");
    f.install("uuid", "me/uuid", "uuid");
    let data = f.data.path().join("plugins").join("data").join("me_uuid");
    std::fs::create_dir_all(&data).unwrap();
    f.core.plugin_remove("me/uuid").unwrap();
    assert!(data.exists(), "still a working directory until the reap");
    assert_eq!(f.list(), Vec::new());
    f.host.events().reaped("me/uuid");
    assert!(!data.exists());
    assert_eq!(
        f.core.plugin_remove("me/uuid").unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn a_late_reap_after_a_quick_reinstall_deletes_nothing() {
    let f = fixture("reinstall");
    let folder = f.install("uuid", "me/uuid", "uuid");
    let data = f.data.path().join("plugins").join("data").join("me_uuid");
    std::fs::create_dir_all(&data).unwrap();
    f.core.plugin_remove("me/uuid").unwrap();
    f.core.plugin_install(path_str(&folder)).unwrap();
    f.host.events().reaped("me/uuid");
    assert!(
        data.exists(),
        "the new process's working directory survives"
    );
}

#[test]
fn the_orphan_sweep_deletes_data_of_plugins_no_longer_installed() {
    let f = fixture("sweep");
    let stray = f.data.path().join("plugins").join("data").join("old_gone");
    std::fs::create_dir_all(&stray).unwrap();
    let kept = f.data.path().join("plugins").join("data").join("me_uuid");
    std::fs::create_dir_all(&kept).unwrap();
    f.install("uuid", "me/uuid", "uuid");
    let deadline = Instant::now() + Duration::from_secs(5);
    while stray.exists() {
        assert!(Instant::now() < deadline, "the sweep never ran");
        std::thread::yield_now();
    }
    assert!(kept.exists());
}

#[test]
fn the_orphan_sweep_skips_when_any_manifest_is_unreadable() {
    let plugins = flash_testkit::Scratch::new("flash-core-plugin-folders", "sweep-invalid");
    let broken = plugins.path().join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    // Write invalid JSON so the manifest read fails with Err(ManifestProblem::Invalid).
    std::fs::write(broken.join("plugin.json"), "{not json").unwrap();
    let toml = format!("[plugins]\nlocal = {{ {:?} = \"\" }}\n", path_str(&broken));
    let gate = Arc::new(GatedManifests::default());
    let f = fixture_with("sweep-invalid", &toml, Arc::clone(&gate) as _);
    let data_dir = f.data.path().join("plugins").join("data").join("me_broken");
    std::fs::create_dir_all(&data_dir).unwrap();
    gate.release();
    f.wait_list("invalid", |l| l[0].0 == PluginState::Invalid as u32);
    assert!(
        data_dir.exists(),
        "an unreadable manifest must not trigger deletion of its data folder"
    );
}

#[test]
fn core_new_reads_no_plugin_folder_and_lists_loading_until_the_loader_read_it() {
    let plugins = flash_testkit::Scratch::new("flash-core-plugin-folders", "loader");
    let folder = plugin_folder(plugins.path(), "uuid", &manifest("me/uuid", "Uuid", "uuid"));
    let toml = format!("[plugins]\nlocal = {{ {:?} = \"\" }}\n", path_str(&folder));
    let gate = Arc::new(GatedManifests::default());
    let f = fixture_with("loader", &toml, Arc::clone(&gate) as _);
    let list = f.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, PluginState::Loading as u32);
    assert_eq!(list[0].2, "", "only the folder is known");
    assert!(
        !gate
            .readers
            .lock()
            .unwrap()
            .contains(&std::thread::current().id()),
        "Core::new never reads a manifest"
    );
    gate.release();
    f.wait_got("PLUGINS_CHANGED", |g| matches!(g, Got::PluginsChanged));
    f.wait_list("read", |l| l[0].0 != PluginState::Loading as u32);
}

/// Reports each packed plugin folder the loader reads.
struct ReportedBoxes(Mutex<mpsc::Sender<PathBuf>>);

impl ManifestSource for ReportedBoxes {
    fn read(&self, folder: &Path) -> Result<Manifest, ManifestProblem> {
        DiskManifests.read(folder)
    }

    fn read_box(&self, folder: &Path) -> Result<Manifest, ManifestProblem> {
        let _ = self.0.lock().unwrap().send(folder.to_owned());
        DiskManifests.read_box(folder)
    }
}

#[test]
fn a_start_loads_store_plugins_when_nothing_else_is_installed() {
    let (sent, folders) = mpsc::channel();
    let pin = "a".repeat(64);
    let f = fixture_with(
        "store-only-start",
        &format!("[plugins.store]\n\"alice/demo\" = \"1.0.0+1 blake3:{pin}\"\n"),
        Arc::new(ReportedBoxes(Mutex::new(sent))),
    );
    let read = folders
        .recv_timeout(Duration::from_secs(10))
        .expect("the loader reads the store plugin at start");
    assert_eq!(
        read,
        crate::store::install::store_package_dir(f.data.path(), "alice/demo")
    );
}

#[test]
fn free_returns_inside_the_cap_while_a_manifest_read_hangs_and_its_result_changes_nothing() {
    let plugins = flash_testkit::Scratch::new("flash-core-plugin-folders", "loader-free");
    let folder = plugin_folder(plugins.path(), "uuid", &manifest("me/uuid", "Uuid", "uuid"));
    let toml = format!("[plugins]\nlocal = {{ {:?} = \"\" }}\n", path_str(&folder));
    let gate = Arc::new(GatedManifests::default());
    let f = fixture_with("loader-free", &toml, Arc::clone(&gate) as _);
    let stray = f.data.path().join("plugins").join("data").join("old_gone");
    std::fs::create_dir_all(&stray).unwrap();
    let started = Instant::now();
    f.core.shutdown();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    gate.release();
    assert!(
        stray.exists(),
        "a read that returns after free deletes nothing"
    );
}

#[test]
fn a_manifest_event_replaces_the_entry_and_fires_one_plugins_changed() {
    let f = fixture("manifest-event");
    let folder = f.install("uuid", "me/uuid", "uuid");
    f.wait_got("PLUGINS_CHANGED", |g| matches!(g, Got::PluginsChanged));
    // The load install's own config write started reads the folder too; a half-written file
    // would read as broken.
    f.core.test_wait_plugins_loaded();
    let renamed = manifest("me/uuid", "Renamed", "uuid");
    std::fs::write(folder.join("plugin.json"), &renamed).unwrap();
    let parsed = Arc::new(serde_json::from_str(&renamed).unwrap());
    f.host.events().manifest("me/uuid", parsed);
    f.wait_got("PLUGINS_CHANGED", |g| matches!(g, Got::PluginsChanged));
    let (_, _, titles) = f.search("renamed", Scope::Root, "");
    assert_eq!(titles, ["Renamed"]);
}

#[test]
fn developer_mode_reaches_the_plugin_log_switch_at_start_and_on_change() {
    let f = fixture("dev-mode");
    assert!(f.host.calls().contains(&Call::Output(false)));
    f.core.setting_set("core.developer_mode", "true").unwrap();
    f.host.wait_for("output on", |c| *c == Call::Output(true));
}

#[test]
fn turning_a_plugin_off_and_on_writes_disabled_and_tells_the_host() {
    let f = fixture("enable");
    f.install("uuid", "me/uuid", "uuid");
    f.core.plugin_set_enabled("me/uuid", false).unwrap();
    assert_eq!(f.list()[0].0, OFF);
    let text = std::fs::read_to_string(f.data.path().join("config.toml")).unwrap();
    assert!(text.contains("disabled = [\"me/uuid\"]"), "{text}");
    f.core.plugin_set_enabled("me/uuid", true).unwrap();
    assert_eq!(f.list()[0].0, READY);
    assert!(
        f.host
            .calls()
            .contains(&Call::SetEnabled("me/uuid".into(), true))
    );
    assert_eq!(
        f.core
            .plugin_set_enabled("me/none", true)
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn the_root_finds_an_entry_by_name_and_by_keyword_and_prewarms_only_on_the_keyword() {
    let f = fixture("entries");
    f.install("GitHub Search", "me/gh", "gh");
    let (_, _, titles) = f.search("github", Scope::Root, "");
    assert_eq!(titles, ["GitHub Search"]);
    assert!(!f.host.calls().iter().any(|c| matches!(c, Call::Prewarm(_))));
    let (q, b, titles) = f.search("gh", Scope::Root, "");
    assert_eq!(titles, ["GitHub Search"]);
    assert!(f.host.calls().contains(&Call::Prewarm("me/gh".into())));
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::OpenPlugin("me/gh\n".into())
    );
    let (q, b, titles) = f.search("gh rust lang", Scope::Root, "");
    assert_eq!(titles, ["GitHub Search"]);
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::OpenPlugin("me/gh\nrust lang".into())
    );
    assert_eq!(f.core.row_item_key(q, b, 0).unwrap(), "plugins:me/gh");
}

#[test]
fn a_hotkey_on_an_entry_opens_its_scope_and_dangles_once_removed() {
    let f = fixture("hotkey");
    f.install("uuid", "me/uuid", "uuid");
    f.core
        .hotkey_set("plugins:me/uuid", "cmd+shift+KeyU")
        .unwrap();
    assert_eq!(
        f.core.hotkey_fired("cmd+shift+KeyU").unwrap(),
        Action::OpenPlugin("me/uuid\n".into())
    );
    f.core.plugin_remove("me/uuid").unwrap();
    assert_eq!(f.core.dangling_shortcuts().unwrap().hotkeys, 1);
}

#[test]
fn a_scope_shows_the_newest_snapshot_in_plugin_order_and_never_waits() {
    let f = fixture("scope");
    f.install("uuid", "me/uuid", "uuid");
    let (q, _, titles) = f.search("", Scope::Plugin, "me/uuid");
    assert!(titles.is_empty(), "nothing answered yet");
    assert!(
        f.host
            .calls()
            .contains(&Call::Want("me/uuid".into(), q, String::new())),
        "{:?}",
        f.host.calls()
    );
    f.host.reply("me/uuid", q, rows3());
    f.wait_got("STALE", |g| matches!(g, Got::Stale));
    let (_, _, titles) = f.search("", Scope::Plugin, "me/uuid");
    assert_eq!(
        titles,
        ["zeta", "alpha", "mid"],
        "the plugin's order, not the titles'"
    );
}

#[test]
fn a_scope_of_an_unknown_or_off_plugin_is_an_empty_block_and_an_empty_id_is_refused() {
    let f = fixture("scope-off");
    f.install("uuid", "me/uuid", "uuid");
    let (_, _, titles) = f.search("x", Scope::Plugin, "me/none");
    assert_eq!(titles, Vec::<String>::new());
    f.core.plugin_set_enabled("me/uuid", false).unwrap();
    let wants = |c: &Call| matches!(c, Call::Want(..));
    let before = f.host.calls().iter().filter(|c| wants(c)).count();
    let (_, _, titles) = f.search("x", Scope::Plugin, "me/uuid");
    assert_eq!(titles, Vec::<String>::new());
    assert_eq!(f.host.calls().iter().filter(|c| wants(c)).count(), before);
    let refused = f.core.search(&crate::search::SearchRequest {
        text: "x",
        scope: Scope::Plugin,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    });
    assert_eq!(refused.unwrap_err().kind(), ErrorKind::InvalidArgument);
}

#[test]
fn a_reply_published_between_the_record_and_the_pin_is_never_lost() {
    let f = fixture("pin-race");
    f.install("uuid", "me/uuid", "uuid");
    let slot = f.core.test_external_slot("me/uuid").unwrap();
    let events = f.host.events();
    let latest = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let hook_latest = Arc::clone(&latest);
    *slot.pin_pause.lock().unwrap() = Some(Arc::new(move || {
        let n = hook_latest.load(std::sync::atomic::Ordering::SeqCst);
        events.rows(
            "me/uuid",
            Arc::new(super::test_support::rows_of(n, rows3())),
        );
    }));
    latest.store(
        f.core.test_latest_query() + 1,
        std::sync::atomic::Ordering::SeqCst,
    );
    let (_, _, titles) = f.search("", Scope::Plugin, "me/uuid");
    *slot.pin_pause.lock().unwrap() = None;
    if titles.is_empty() {
        f.wait_got("STALE", |g| matches!(g, Got::Stale));
    } else {
        assert_eq!(titles, ["zeta", "alpha", "mid"]);
    }
}

#[test]
fn every_action_kind_and_pick_resolves_the_snapshot_its_block_came_from() {
    let f = fixture("activate");
    f.install("uuid", "me/uuid", "uuid");
    let (q, _, _) = f.search("", Scope::Plugin, "me/uuid");
    f.host.reply("me/uuid", q, rows3());
    f.wait_got("STALE", |g| matches!(g, Got::Stale));
    let (q, b, _) = f.search("", Scope::Plugin, "me/uuid");
    assert_eq!(
        f.core.row_item_key(q, b, 0).unwrap(),
        "pluginrows:me/uuid#r1"
    );
    let sample_path = if cfg!(windows) { r"C:\tmp\a" } else { "/tmp/a" };
    let picks = [
        (Pick::Primary, Action::CopyText("one".into())),
        (Pick::Alternate, Action::PasteText("two".into())),
        (Pick::Action3, Action::OpenUrl("https://example.com".into())),
        (Pick::Action4, Action::OpenFile(sample_path.into())),
        (Pick::Action5, Action::RevealFile(sample_path.into())),
        (Pick::Action6, Action::SetQuery("q2".into())),
        (Pick::Action7, Action::Pending),
    ];
    for (pick, want) in picks {
        assert_eq!(f.core.activate(q, b, 0, pick).unwrap(), want, "{pick:?}");
    }
    assert!(f.host.calls().contains(&Call::Run(
        "me/uuid".into(),
        "r1".into(),
        "star".into(),
        Some(serde_json::json!({"n": 1}))
    )));
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Action8).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    let list = f.core.row_actions(q, b, 0).unwrap();
    assert_eq!(list.len(), if cfg!(target_os = "linux") { 7 } else { 8 });
    assert_eq!(list[2].pick, Pick::Action3);
    assert_eq!(&*list[0].footer, "Copy");
    assert_eq!(
        list[6].flags,
        crate::row_actions::ROW_ACTION_FLAG_DESTRUCTIVE
    );
    if cfg!(not(target_os = "linux")) {
        assert_eq!(
            list[7].kind,
            crate::row_actions::RowActionKind::ConfigurePlugin
        );
    } else {
        assert_eq!(list.len(), 7);
    }
    // Four newer replies push this block's snapshot out of the ring.
    for n in 0..4 {
        f.host.reply("me/uuid", q + n, rows3());
    }
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn a_row_keeps_its_item_key_across_snapshots() {
    let f = fixture("item-key");
    f.install("uuid", "me/uuid", "uuid");
    let (q, _, _) = f.search("", Scope::Plugin, "me/uuid");
    f.host.reply("me/uuid", q, rows3());
    f.wait_got("STALE", |g| matches!(g, Got::Stale));
    let (q1, b1, _) = f.search("", Scope::Plugin, "me/uuid");
    let first = f.core.row_item_key(q1, b1, 1).unwrap();
    f.host.reply("me/uuid", q1, rows3());
    let (q2, b2, _) = f.search("", Scope::Plugin, "me/uuid");
    assert_eq!(f.core.row_item_key(q2, b2, 1).unwrap(), first);
}

#[test]
fn a_run_follow_up_becomes_a_plugin_action_and_refresh_sends_under_a_reserved_number() {
    let f = fixture("follow-up");
    f.install("uuid", "me/uuid", "uuid");
    let latest = f.core.test_latest_query();
    f.host.events().follow_up(
        "me/uuid",
        Some(flash_plugin_protocol::row::FollowUp::CopyText {
            text: "done".into(),
        }),
        true,
    );
    f.wait_got("PLUGIN_ACTION", |g| {
        matches!(g, Got::PluginAction { plugin, action }
            if plugin == "me/uuid" && *action == Action::CopyText("done".into()))
    });
    let Call::Refresh(_, n) = f
        .host
        .wait_for("refresh", |c| matches!(c, Call::Refresh(..)))
    else {
        unreachable!()
    };
    assert!(n > latest);
    assert_eq!(f.core.test_latest_query(), latest, "the latest query stays");
}

#[test]
fn built_in_rows_refuse_picks_past_alternate() {
    let f = fixture("built-in-picks");
    let (q, b, titles) = f.search("2+2", Scope::Root, "");
    assert_eq!(titles, ["4"]);
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Action3).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn free_asks_the_plugins_to_stop_before_it_waits_for_them() {
    let f = fixture("stop-order");
    f.install("uuid", "me/uuid", "uuid");
    f.core.shutdown();
    let calls = f.host.calls();
    let begin = calls.iter().position(|c| *c == Call::BeginStop).unwrap();
    let finish = calls.iter().position(|c| *c == Call::FinishStop).unwrap();
    assert!(begin < finish);
}

#[test]
fn logs_never_name_a_plugin_or_its_folder() {
    let capture = crate::test_log::capture();
    let f = fixture("logs");
    let folder = f.install("Secret Name", "me/secret", "sec");
    let (q, _, _) = f.search("sec query", Scope::Plugin, "me/secret");
    f.host.reply("me/secret", q, rows3());
    f.core.plugin_remove("me/secret").unwrap();
    drop(f);
    let lines = capture.all_lines().join("\n");
    for secret in [
        "me/secret",
        "Secret Name",
        "sec query",
        path_str(&folder),
        "zeta",
    ] {
        assert!(!lines.contains(secret), "{secret} in the log");
    }
}

#[test]
fn a_host_state_shows_its_words_in_the_list_and_on_the_entry_row() {
    let f = fixture("state-words");
    f.install("uuid", "me/uuid", "uuid");
    f.host.set_state("me/uuid", HostState::Crashed, false);
    f.wait_list("crashed", |l| l[0].0 == PluginState::Crashed as u32);
    assert_eq!(f.list()[0].3, "Stopped after repeated crashes");
    f.host
        .set_state("me/uuid", HostState::OldNode("v22.23.1".into()), false);
    f.wait_list("old node", |l| l[0].0 == PluginState::OldNode as u32);
    assert_eq!(f.list()[0].3, "Needs Node.js 24.12 or newer (v22.23.1)");
    f.host.set_state("me/uuid", HostState::Ready, true);
    f.wait_list("running", |l| l[0].1 == crate::abi::PLUGIN_FLAG_RUNNING);
}

#[test]
fn a_new_plugin_folder_with_a_control_character_is_revealed_not_opened_in_an_editor() {
    use std::collections::HashMap;

    use super::menu_input_create::pick_editor_action_from;
    use crate::plugins::projects::sources::MACOS_SOURCES;

    let editors = |launch: &str| -> HashMap<String, String> {
        MACOS_SOURCES
            .iter()
            .map(|spec| (spec.app_id.to_owned(), launch.to_owned()))
            .collect()
    };
    let pick = |folder: &str, apps: &HashMap<String, String>| {
        pick_editor_action_from(MACOS_SOURCES, folder, "", apps, true)
    };
    let apps = editors("/Applications/Editor.app");
    let plain = pick("/work/me-demo", &apps);
    assert!(matches!(plain, Action::OpenInApp(_)), "{plain:?}");
    for folder in ["/work/me\n/etc", "/work/me\r", "/work/me\0"] {
        assert_eq!(
            pick(folder, &apps),
            Action::RevealFile(folder.to_owned()),
            "{folder:?}"
        );
    }
    assert_eq!(
        pick("/work/me-demo", &editors("/Applications/Ed\nitor.app")),
        Action::RevealFile("/work/me-demo".to_owned())
    );
}
