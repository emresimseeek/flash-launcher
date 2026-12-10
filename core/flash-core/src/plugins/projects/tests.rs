//! Integration tests for the Projects and Obsidian plugins through `Core`.

use std::fs;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

#[cfg(target_os = "macos")]
use flash_store::rusqlite::Connection;

use crate::abi::Scope;
#[cfg(target_os = "macos")]
use crate::abi::{Pick, ProjectSource, RecordKind};
#[cfg(target_os = "macos")]
use crate::action::Action;
use crate::core::{Core, CoreConfig};
#[cfg(target_os = "macos")]
use crate::error::ErrorKind;
#[cfg(target_os = "macos")]
use crate::plugins::apps::AppRecord;
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::wait_for;

fn start_core(dir: &Path, home: &Path, integrations: bool) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        home_dir: Some(home.to_path_buf()),
        events: Some(sink),
        integrations,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn scope_req(scope: Scope, text: &str) -> SearchRequest<'_> {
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

fn search_rows(
    core: &Core,
    rx: &Receiver<Got>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<crate::test_support::block::Row>) {
    let qno = core.search(&scope_req(scope, text)).unwrap();
    let Got::Results { block_no, rows, .. } = wait_for(
        rx,
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == qno),
    ) else {
        unreachable!();
    };
    (qno, block_no, rows)
}

#[cfg(target_os = "macos")]
fn write_vscode_fixture(root: &Path, home: &Path, folders: &[PathBuf]) -> AppRecord {
    let bundle = root.join("Visual Studio Code.app");
    let app_dir = bundle.join("Contents/Resources/app");
    fs::create_dir_all(&app_dir).unwrap();
    fs::write(
        app_dir.join("product.json"),
        r#"{"nameShort":"Code","sharedDataFolderName":".vscode-shared"}"#,
    )
    .unwrap();
    let db = home.join(".vscode-shared/sharedStorage/state.vscdb");
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    let conn = Connection::open(&db).unwrap();
    conn.execute(
        "CREATE TABLE IF NOT EXISTS ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)",
        [],
    )
    .unwrap();
    let entries: Vec<serde_json::Value> = folders
        .iter()
        .map(|f| {
            fs::create_dir_all(f).unwrap();
            serde_json::json!({ "folderUri": format!("file://{}", f.to_str().unwrap()) })
        })
        .collect();
    let payload = serde_json::json!({ "entries": entries }).to_string();
    conn.execute(
        "INSERT INTO ItemTable (key, value) VALUES ('history.recentlyOpenedPathsList', ?1)",
        [payload],
    )
    .unwrap();
    AppRecord {
        stable_id: "com.microsoft.VSCode".to_owned(),
        name: "Visual Studio Code".to_owned(),
        alt_names: Vec::new(),
        launch: bundle.to_str().unwrap().to_owned(),
        icon_key: "com.microsoft.VSCode".to_owned(),
        reveal_path: bundle.to_str().unwrap().to_owned(),
        modified_ms: 0,
    }
}

#[cfg(target_os = "macos")]
fn obsidian_app_record(root: &Path) -> AppRecord {
    let bundle = root.join("Obsidian.app");
    AppRecord {
        stable_id: "md.obsidian".to_owned(),
        name: "Obsidian".to_owned(),
        alt_names: Vec::new(),
        launch: bundle.to_str().unwrap().to_owned(),
        icon_key: "md.obsidian".to_owned(),
        reveal_path: bundle.to_str().unwrap().to_owned(),
        modified_ms: 0,
    }
}

#[test]
fn without_the_flag_nothing_answers_or_reads() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_no_flag");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let (core, rx) = start_core(&dir.path().join("data"), &home, false);
    core.setting_set("projects.enabled", "true").unwrap();
    core.setting_set("obsidian.enabled", "true").unwrap();

    let (_, _, proj_rows) = search_rows(&core, &rx, Scope::Projects, "");
    assert_eq!(proj_rows.len(), 0);
    let (_, _, obs_rows) = search_rows(&core, &rx, Scope::Obsidian, "");
    assert_eq!(obs_rows.len(), 0);

    let (_, _, cmd_rows) = search_rows(&core, &rx, Scope::Root, "search projects");
    assert!(!cmd_rows.iter().any(|r| r.title == "Search Projects"));
}

#[test]
fn with_the_switch_off_nothing_answers_or_reads() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_switch_off");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let (core, rx) = start_core(&dir.path().join("data"), &home, true);

    let (_, _, proj_rows) = search_rows(&core, &rx, Scope::Projects, "");
    assert_eq!(proj_rows.len(), 0);
    let (_, _, obs_rows) = search_rows(&core, &rx, Scope::Obsidian, "");
    assert_eq!(obs_rows.len(), 0);
}

#[test]
fn scope_left_on_an_idle_scope_is_ok() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_scope_left_idle");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let (core, _rx) = start_core(&dir.path().join("data"), &home, true);
    core.scope_left(Scope::Projects).unwrap();
    core.scope_left(Scope::Obsidian).unwrap();
    core.scope_left(Scope::Root).unwrap();
}

// Windows source table ships empty until the Windows session's adoption request lands.
#[cfg(target_os = "macos")]
#[test]
fn the_entry_commands_follow_presence_and_lifecycle() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_lifecycle");
    let home = dir.path().join("home");
    let p1 = home.join("code/alpha");
    let p2 = home.join("code/beta");
    let vscode = write_vscode_fixture(dir.path(), &home, &[p1.clone(), p2.clone()]);

    let (core, rx) = start_core(&dir.path().join("data"), &home, true);
    core.apps_sync(&[vscode]).unwrap();
    // Switch still off -> command absent.
    let (_, _, rows_off) = search_rows(&core, &rx, Scope::Root, "search projects");
    assert!(!rows_off.iter().any(|r| r.title == "Search Projects"));

    // Turn switch on -> command present.
    core.setting_set("projects.enabled", "true").unwrap();
    let (q_cmd, b_cmd, rows_on) = search_rows(&core, &rx, Scope::Root, "search projects");
    let cmd_idx = rows_on
        .iter()
        .position(|r| r.title == "Search Projects")
        .expect("Search Projects command present");
    let act = core
        .activate(q_cmd, b_cmd, u32::try_from(cmd_idx).unwrap(), Pick::Primary)
        .unwrap();
    assert_eq!(act, Action::ShowList("projects".to_owned()));

    // Wait for loader to finish and post Stale.
    wait_for(&rx, |g| matches!(g, Got::Stale));

    let (q_proj, b_proj, proj_rows) = search_rows(&core, &rx, Scope::Projects, "");
    assert_eq!(proj_rows.len(), 2);
    assert_eq!(proj_rows[0].title, "alpha");
    assert_eq!(proj_rows[0].kind, RecordKind::Project as u16);
    assert_eq!(proj_rows[1].title, "beta");

    // Primary opens in app with documents mode; Alternate reveals.
    let open = core.activate(q_proj, b_proj, 0, Pick::Primary).unwrap();
    match open {
        Action::OpenInApp(arg) => {
            let lines: Vec<&str> = arg.split('\n').collect();
            assert_eq!(lines[0], "documents");
            assert!(lines[1].ends_with("Visual Studio Code.app"));
            assert_eq!(lines[2], p1.to_str().unwrap());
        }
        other => panic!("expected OpenInApp, got {other:?}"),
    }
    let reveal = core.activate(q_proj, b_proj, 0, Pick::Alternate).unwrap();
    assert_eq!(reveal, Action::RevealFile(p1.to_str().unwrap().to_owned()));

    // Leaving scope frees the loaded list.
    core.scope_left(Scope::Projects).unwrap();
    let (_, _, after_leave) = search_rows(&core, &rx, Scope::Projects, "");
    assert_eq!(after_leave.len(), 1);
    assert_eq!(after_leave[0].title, "Reading recent projects\u{2026}");
}

// Windows source table ships empty until the Windows session's adoption request lands.
#[cfg(target_os = "macos")]
#[test]
fn hotkeys_and_dangling_work_without_a_load() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_hotkey_dangling");
    let home = dir.path().join("home");
    let p1 = home.join("code/alpha");
    let vscode = write_vscode_fixture(dir.path(), &home, std::slice::from_ref(&p1));
    let (core, _rx) = start_core(&dir.path().join("data"), &home, true);
    core.apps_sync(&[vscode]).unwrap();
    core.setting_set("projects.enabled", "true").unwrap();

    let key = format!("projects:com.microsoft.VSCode:{}", p1.to_str().unwrap());
    core.hotkey_set(&key, "alt+shift+KeyP").unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 0);

    // Firing the hotkey opens the project without ever opening the scope.
    let act = core.hotkey_fired("alt+shift+KeyP").unwrap();
    assert!(matches!(act, Action::OpenInApp(_)));

    // Turning the switch off makes the hotkey dangling; turning it back on clears it.
    core.setting_set("projects.enabled", "false").unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 1);
    core.setting_set("projects.enabled", "true").unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 0);

    // Removing the editor app makes the hotkey dangling and activation NOT_FOUND.
    core.apps_changed(&[], &["com.microsoft.VSCode"]).unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 1);
    assert_eq!(
        core.hotkey_fired("alt+shift+KeyP").map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

// Windows source table ships empty until the Windows session's adoption request lands.
#[cfg(target_os = "macos")]
#[test]
fn a_late_xcode_supply_merges_and_closed_supply_is_dropped() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_xcode_supply");
    let home = dir.path().join("home");
    let proj = home.join("code/MyApp.xcodeproj");
    fs::create_dir_all(&proj).unwrap();

    let xcode = AppRecord {
        stable_id: "com.apple.dt.Xcode".to_owned(),
        name: "Xcode".to_owned(),
        alt_names: Vec::new(),
        launch: "/Applications/Xcode.app".to_owned(),
        icon_key: "com.apple.dt.Xcode".to_owned(),
        reveal_path: "/Applications/Xcode.app".to_owned(),
        modified_ms: 0,
    };
    let (core, rx) = start_core(&dir.path().join("data"), &home, true);
    core.apps_sync(&[xcode]).unwrap();
    core.setting_set("projects.enabled", "true").unwrap();

    // Supply while scope is closed is dropped.
    core.projects_supply(ProjectSource::Xcode, &[proj.to_str().unwrap()])
        .unwrap();

    // Open scope -> initial load finishes with 0 Xcode rows (closed supply was not kept).
    let _ = search_rows(&core, &rx, Scope::Projects, "");
    wait_for(&rx, |g| matches!(g, Got::Stale));
    let (_, _, initial_rows) = search_rows(&core, &rx, Scope::Projects, "");
    assert_eq!(initial_rows.len(), 0);

    // Late supply while scope is open merges and posts Stale.
    core.projects_supply(ProjectSource::Xcode, &[proj.to_str().unwrap()])
        .unwrap();
    wait_for(&rx, |g| matches!(g, Got::Stale));
    let (_, _, merged_rows) = search_rows(&core, &rx, Scope::Projects, "");
    assert_eq!(merged_rows.len(), 1);
    assert_eq!(merged_rows[0].title, "MyApp");
}

// Windows source table ships empty until the Windows session's adoption request lands.
#[cfg(target_os = "macos")]
#[test]
fn obsidian_blocked_vault_create_rows_and_daily_hotkey() {
    let dir = flash_testkit::Scratch::new("flash-core", "int1_obsidian");
    let home = dir.path().join("home");
    let app_support = home.join("Library/Application Support");
    let open_vault = home.join("VaultOpen");
    let blocked_vault = home.join("Documents/VaultSecret");
    fs::create_dir_all(&open_vault).unwrap();
    fs::create_dir_all(&blocked_vault).unwrap();
    fs::write(open_vault.join("Meeting.md"), "# Meeting").unwrap();
    fs::write(blocked_vault.join("Hidden.md"), "# Secret").unwrap();

    fs::create_dir_all(app_support.join("obsidian")).unwrap();
    let obs_json = serde_json::json!({
        "vaults": {
            "v_open": { "path": open_vault.to_str().unwrap(), "ts": 2000 },
            "v_priv": { "path": blocked_vault.to_str().unwrap(), "ts": 1000 }
        }
    })
    .to_string();
    fs::write(app_support.join("obsidian/obsidian.json"), obs_json).unwrap();

    let (core, rx) = start_core(&dir.path().join("data"), &home, true);
    core.files_set_blocked(&[home.join("Documents").to_str().unwrap()])
        .unwrap();
    core.apps_sync(&[obsidian_app_record(dir.path())]).unwrap();
    core.setting_set("obsidian.enabled", "true").unwrap();

    // Daily note hotkey works without loading the scope.
    core.hotkey_set("obsidian:daily/v_open", "alt+shift+KeyD")
        .unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 0);
    assert_eq!(
        core.hotkey_fired("alt+shift+KeyD").unwrap(),
        Action::OpenUrl("obsidian://daily?vault=v_open".to_owned())
    );

    // Tail rows cannot take a hotkey.
    assert!(
        core.hotkey_set("obsidian_tail:access", "alt+shift+KeyX")
            .is_err()
    );

    // Enter Obsidian scope and wait for load.
    let _ = search_rows(&core, &rx, Scope::Obsidian, "");
    wait_for(&rx, |g| matches!(g, Got::Stale));

    // Empty query lists Daily/Vault rows, open note (never blocked note), and ends with access row.
    let (q_empty, b_empty, empty_rows) = search_rows(&core, &rx, Scope::Obsidian, "");
    assert!(empty_rows.iter().any(|r| r.title == "Meeting"));
    assert!(!empty_rows.iter().any(|r| r.title == "Hidden"));
    let last = empty_rows.last().unwrap();
    assert_eq!(last.title, "Flash may not read the notes in VaultSecret");
    let access_act = core
        .activate(
            q_empty,
            b_empty,
            u32::try_from(empty_rows.len() - 1).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(access_act, Action::FlashCommand("files_access".to_owned()));

    // Typed query ends with Create Note rows.
    let (q_typed, b_typed, typed_rows) = search_rows(&core, &rx, Scope::Obsidian, "meet");
    let create_idx = typed_rows
        .iter()
        .position(|r| r.title.starts_with("Create Note"))
        .expect("Create Note tail row present");
    let create_act = core
        .activate(
            q_typed,
            b_typed,
            u32::try_from(create_idx).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(
        create_act,
        Action::OpenUrl("obsidian://new?vault=v_open&name=meet".to_owned())
    );
}
