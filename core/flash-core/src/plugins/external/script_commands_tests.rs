//! Core tests for script command folders: install, list flags, root rows, activation answers,
//! keyword and slug rules, and cross-OS parity.

use std::fs;
use std::path::Path;

use flash_plugin_host::ScriptOutcome;

use super::test_support::fixture;
use crate::abi::{PLUGIN_FLAG_SCRIPTS, Pick, PluginState, Scope};
use crate::action::Action;
use crate::test_support::events::Got;

fn write_script(dir: &Path, name: &str, body: &str) {
    let p = dir.join(name);
    fs::write(&p, body).unwrap();
    #[cfg(unix)]
    if body.starts_with("#!") {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn scripts_install_lists_with_flag_searches_and_activates() {
    let f = fixture("scripts-e2e");
    let sdir = f.data.path().join("my-scripts");
    fs::create_dir_all(&sdir).unwrap();
    // Both OSes get one runnable "Hello" script and skip the other OS's file silently.
    write_script(
        &sdir,
        "hello.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Hello Script\n# @flash.mode compact\n# @flash.keyword hi\n# @flash.description Greet\necho hi\n",
    );
    write_script(
        &sdir,
        "hello.cmd",
        "REM @flash.schemaVersion 1\nREM @flash.title Hello Script\nREM @flash.mode compact\nREM @flash.keyword hi\nREM @flash.description Greet\necho hi\n",
    );
    write_script(
        &sdir,
        "arg.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title With Arg\n# @flash.mode silent\n# @flash.keyword say\n# @flash.argument Message\necho $1\n",
    );
    write_script(
        &sdir,
        "arg.cmd",
        "REM @flash.schemaVersion 1\nREM @flash.title With Arg\nREM @flash.mode silent\nREM @flash.keyword say\nREM @flash.argument Message\necho %1\n",
    );

    f.core.scripts_install(sdir.to_str().unwrap()).unwrap();
    let list = f.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, PluginState::Ready as u32);
    assert_eq!(list[0].1 & PLUGIN_FLAG_SCRIPTS, PLUGIN_FLAG_SCRIPTS);
    assert_eq!(list[0].2, "scripts/my-scripts");
    assert_eq!(list[0].3, "");

    // Search by keyword ranks Hello Script first (Alias tier).
    let (qno, bno, titles) = f.search("hi", Scope::Root, "");
    assert_eq!(titles.first().map(String::as_str), Some("Hello Script"));

    // Primary activates compact -> Pending; Alternate reveals the script.
    let act = f.core.activate(qno, bno, 0, Pick::Primary).unwrap();
    assert_eq!(act, Action::Pending);
    let alt = f.core.activate(qno, bno, 0, Pick::Alternate).unwrap();
    assert!(matches!(alt, Action::RevealFile(p) if p.contains("hello.")));

    // Host reports ScriptOutcome::Exited -> PluginAction with ShowMessage.
    let file = if cfg!(windows) {
        "hello.cmd"
    } else {
        "hello.sh"
    };
    f.host.events().script_finished(
        "scripts/my-scripts",
        file,
        ScriptOutcome::Exited {
            code: 0,
            last_line: "all good".to_owned(),
        },
    );
    let got = f.wait_got("show_message", |g| {
        matches!(
            g,
            Got::PluginAction { action: Action::ShowMessage(msg), .. } if msg == "all good"
        )
    });
    assert!(matches!(got, Got::PluginAction { .. }));

    // Script with argument and no arg typed -> SetQuery "say ".
    let (qno2, bno2, _) = f.search("say", Scope::Root, "");
    let arg_act = f.core.activate(qno2, bno2, 0, Pick::Primary).unwrap();
    assert_eq!(arg_act, Action::SetQuery("say ".to_owned()));

    // With argument typed -> silent mode returns Action::None.
    let (qno3, bno3, _) = f.search("say hello", Scope::Root, "");
    let run_silent = f.core.activate(qno3, bno3, 0, Pick::Primary).unwrap();
    assert_eq!(run_silent, Action::None);
}

#[test]
fn scripts_install_refuses_plugin_folder_and_slug_collision() {
    let f = fixture("scripts-refusal");
    let pdir = f.data.path().join("real-plugin");
    fs::create_dir_all(&pdir).unwrap();
    fs::write(pdir.join("plugin.json"), "{}").unwrap();
    let err = f.core.scripts_install(pdir.to_str().unwrap()).unwrap_err();
    assert!(err.to_string().contains("plugin"));

    // Slug collision between two folders with the same slug.
    let a = f.data.path().join("a").join("tools");
    let b = f.data.path().join("b").join("Tools!");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    write_script(
        &a,
        "t.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title T\n# @flash.mode compact\n",
    );
    write_script(
        &b,
        "t.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title T2\n# @flash.mode compact\n",
    );
    f.core.scripts_install(a.to_str().unwrap()).unwrap();
    assert!(f.core.scripts_install(b.to_str().unwrap()).is_err());
}

#[test]
fn removed_script_folder_waits_for_reap_before_deleting_data_dir() {
    let f = fixture("scripts-reap-delete");
    let sdir = f.data.path().join("reap-scripts");
    fs::create_dir_all(&sdir).unwrap();
    write_script(
        &sdir,
        "hello.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Hello\n# @flash.mode compact\n",
    );
    write_script(
        &sdir,
        "hello.cmd",
        "REM @flash.schemaVersion 1\nREM @flash.title Hello\nREM @flash.mode compact\n",
    );

    f.core.scripts_install(sdir.to_str().unwrap()).unwrap();
    let data_dir = f.data.path().join("plugins/data/scripts_reap-scripts");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(data_dir.join("state.txt"), "alive").unwrap();

    // Removing the script folder must not delete its data dir before the host reports it reaped.
    f.core.plugin_remove("scripts/reap-scripts").unwrap();
    assert!(
        data_dir.exists(),
        "script data dir was deleted before HostEvents::reaped"
    );

    // Once the host reports the script folder reaped, the data dir is deleted.
    f.host.events().reaped("scripts/reap-scripts");
    assert!(
        !data_dir.exists(),
        "script data dir remained after HostEvents::reaped"
    );
}

#[test]
fn full_output_script_degrades_to_show_message_when_views_disabled() {
    let f = fixture("full-output-no-views");
    let sdir = f.data.path().join("full-scripts");
    fs::create_dir_all(&sdir).unwrap();
    write_script(
        &sdir,
        "report.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Report\n# @flash.mode fullOutput\necho line1\n",
    );
    write_script(
        &sdir,
        "report.cmd",
        "REM @flash.schemaVersion 1\nREM @flash.title Report\nREM @flash.mode fullOutput\necho line1\n",
    );

    f.core.scripts_install(sdir.to_str().unwrap()).unwrap();
    let file = if cfg!(windows) {
        "report.cmd"
    } else {
        "report.sh"
    };
    f.host.events().script_finished(
        "scripts/full-scripts",
        file,
        ScriptOutcome::Exited {
            code: 0,
            last_line: "line1".to_owned(),
        },
    );
    let _got = f.wait_got("show_message", |g| {
        matches!(
            g,
            Got::PluginAction {
                plugin,
                action: Action::ShowMessage(m),
            } if plugin == "scripts/full-scripts" && m == "line1"
        )
    });
}

#[test]
fn inline_script_renders_cached_live_output_and_multi_arg_community_import_works() {
    let f = fixture("scripts-v2");
    let sdir = f.data.path().join("v2-scripts");
    fs::create_dir_all(&sdir).unwrap();
    write_script(
        &sdir,
        "status.sh",
        "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Live Status\n# @flash.mode inline\n# @flash.refreshTime 1m\necho ok\n",
    );
    write_script(
        &sdir,
        "status.cmd",
        "REM @flash.schemaVersion 1\nREM @flash.title Live Status\nREM @flash.mode inline\nREM @flash.refreshTime 1m\necho ok\n",
    );
    write_script(
        &sdir,
        "deploy.sh",
        "#!/bin/sh\n# @tool.schemaVersion 1\n# @tool.title Community Deploy\n# @tool.mode compact\n# @tool.keyword dep\n# @tool.packageName Ops\n# @tool.argument1 { \"type\": \"text\", \"placeholder\": \"Env\" }\n# @tool.argument2 { \"type\": \"text\", \"placeholder\": \"Note\", \"optional\": true, \"percentEncoded\": true }\necho ok\n",
    );
    write_script(
        &sdir,
        "deploy.cmd",
        "REM @tool.schemaVersion 1\nREM @tool.title Community Deploy\nREM @tool.mode compact\nREM @tool.keyword dep\nREM @tool.packageName Ops\nREM @tool.argument1 { \"type\": \"text\", \"placeholder\": \"Env\" }\nREM @tool.argument2 { \"type\": \"text\", \"placeholder\": \"Note\", \"optional\": true, \"percentEncoded\": true }\necho ok\n",
    );

    f.core.scripts_install(sdir.to_str().unwrap()).unwrap();

    // 1. Inline script: simulate host finishing a run, then search shows cached output in accessory.
    let status_file = if cfg!(windows) {
        "status.cmd"
    } else {
        "status.sh"
    };
    f.host.events().script_finished(
        "scripts/v2-scripts",
        status_file,
        ScriptOutcome::Exited {
            code: 0,
            last_line: "42 GB free".to_owned(),
        },
    );
    let qno = f
        .core
        .search(&crate::search::SearchRequest {
            text: "Live Status",
            scope: Scope::Root,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let got = f.wait_got(
        "inline_results",
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == qno),
    );
    match got {
        Got::Results { rows, .. } => {
            let row = rows
                .iter()
                .find(|r| r.title == "Live Status")
                .expect("inline script row present");
            assert_eq!(row.accessory, "42 GB free");
        }
        other => panic!("unexpected event {other:?}"),
    }

    // 2. Imported community script with optional 2nd argument runs with 1 arg or 2 args.
    let (q1, b1, titles1) = f.search("dep", Scope::Root, "");
    assert_eq!(
        titles1.first().map(String::as_str),
        Some("Community Deploy")
    );
    assert_eq!(
        f.core.activate(q1, b1, 0, Pick::Primary).unwrap(),
        Action::SetQuery("dep ".to_owned())
    );
    let (q2, b2, _) = f.search("dep prod", Scope::Root, "");
    assert_eq!(
        f.core.activate(q2, b2, 0, Pick::Primary).unwrap(),
        Action::Pending
    );
    let (q3, b3, _) = f.search("dep prod hello world", Scope::Root, "");
    assert_eq!(
        f.core.activate(q3, b3, 0, Pick::Primary).unwrap(),
        Action::Pending
    );
}
