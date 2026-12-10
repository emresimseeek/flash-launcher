//! Unit tests for sandboxed box plugins in `flash-core`: install, flags, states, and box action
//! file policy.

use std::fs;
use std::path::Path;

use flash_plugin_host::HostState;
use flash_plugin_protocol::row::Action as PluginAction;
use flash_testkit::Scratch;

use super::box_actions::resolve_row_action;
use super::service::{data_folder_name, data_root};
use super::test_support::{fixture, path_str};
use crate::abi::{PLUGIN_FLAG_BOX, PluginState};
use crate::action::Action;
use crate::error::Error;

const WASM_COMPONENT_MAGIC: [u8; 8] = [0x00, 0x61, 0x73, 0x6D, 0x0D, 0x00, 0x01, 0x00];
const PNG_MAGIC: [u8; 16] = [
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0,
];

fn write_box_plugin(root: &Path, id: &str, name: &str, keyword: Option<&str>) {
    fs::create_dir_all(root).unwrap();
    let kw = keyword.map_or_else(String::new, |k| format!(r#","keyword":"{k}""#));
    let manifest = format!(
        r#"{{"id":"{id}","name":"{name}","version":"0.1.0","description":"Box test","author":"Test","api":"1.0"{kw}}}"#
    );
    fs::write(root.join("plugin.json"), manifest).unwrap();
    fs::write(root.join("plugin.wasm"), WASM_COMPONENT_MAGIC).unwrap();
}

#[test]
fn install_box_sets_box_flag_and_removes_cleanly() {
    let f = fixture("box-install");
    let plugin_dir = f.plugins.path().join("demo-box");
    write_box_plugin(&plugin_dir, "demo/box", "Demo Box", Some("bx"));

    f.core.plugin_install_box(path_str(&plugin_dir)).unwrap();

    let rows = f.list();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, PluginState::Ready as u32);
    assert_ne!(rows[0].1 & PLUGIN_FLAG_BOX, 0);
    assert_eq!(rows[0].2, "demo/box");

    f.host.set_state("demo/box", HostState::Preparing, false);
    let rows = f.list();
    assert_eq!(rows[0].0, PluginState::Preparing as u32);
    assert!(rows[0].3.contains("Preparing"));

    f.host.set_state("demo/box", HostState::NoBox, false);
    let rows = f.list();
    assert_eq!(rows[0].0, PluginState::NoBox as u32);
    assert!(rows[0].3.contains("sandbox"));

    f.core.plugin_remove("demo/box").unwrap();
    assert_eq!(f.list().len(), 0);
    f.core.shutdown();
}

#[test]
fn install_box_rejects_local_manifest_with_exec() {
    let f = fixture("box-reject-exec");
    let plugin_dir = f.plugins.path().join("bad-box");
    fs::create_dir_all(&plugin_dir).unwrap();
    fs::write(
        plugin_dir.join("plugin.json"),
        r#"{"id":"demo/bad","name":"Bad","version":"0.1.0","description":"Bad","author":"Test","api":"1.0","runtime":"node","main":"index.mjs"}"#,
    )
    .unwrap();
    fs::write(plugin_dir.join("plugin.wasm"), WASM_COMPONENT_MAGIC).unwrap();

    let err = f
        .core
        .plugin_install_box(path_str(&plugin_dir))
        .unwrap_err();
    assert!(matches!(err, Error::PluginRefused { .. }));
    f.core.shutdown();
}

#[test]
fn box_action_policy_enforces_folder_bounds_and_image_sniff() {
    let dir = Scratch::new("flash-core-plugins", "box-action-policy");
    let plugin_id = "demo/img";
    let pdata = data_root(dir.path()).join(data_folder_name(plugin_id));
    fs::create_dir_all(&pdata).unwrap();
    fs::write(pdata.join("ok.png"), PNG_MAGIC).unwrap();
    fs::write(pdata.join("mismatch.jpg"), PNG_MAGIC).unwrap();
    fs::write(pdata.join("text.png"), b"not an image at all").unwrap();

    let open = PluginAction::OpenFile {
        title: "Open".to_owned(),
        path: "ok.png".to_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&open, true, plugin_id, Some(dir.path()), false),
        Err(Error::PluginRefused { .. })
    ));

    let copy_img = PluginAction::CopyImage {
        title: "Copy".to_owned(),
        path: "ok.png".to_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    let resolved = resolve_row_action(&copy_img, true, plugin_id, Some(dir.path()), false).unwrap();
    let Action::CopyImage(arg) = resolved else {
        panic!("expected CopyImage");
    };
    assert!(arg.starts_with("png\n"));
    assert!(arg.ends_with("ok.png"));

    let copy_file_ok = PluginAction::CopyFile {
        title: "Copy file".to_owned(),
        path: "ok.png".to_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&copy_file_ok, true, plugin_id, Some(dir.path()), false),
        Ok(Action::CopyFile(_))
    ));

    let copy_file_mismatch = PluginAction::CopyFile {
        title: "Copy file".to_owned(),
        path: "mismatch.jpg".to_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(
            &copy_file_mismatch,
            true,
            plugin_id,
            Some(dir.path()),
            false
        ),
        Err(Error::PluginRefused { .. })
    ));

    let copy_img_fake = PluginAction::CopyImage {
        title: "Copy".to_owned(),
        path: "text.png".to_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&copy_img_fake, true, plugin_id, Some(dir.path()), false),
        Err(Error::PluginRefused { .. })
    ));

    let escape = PluginAction::CopyImage {
        title: "Copy".to_owned(),
        path: "../ok.png".to_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&escape, true, plugin_id, Some(dir.path()), false),
        Err(Error::PluginRefused { .. })
    ));
}

#[test]
fn local_copy_file_action_checks_path_existence_and_kind() {
    let dir = Scratch::new("flash-core-plugins", "local-copy-file-policy");
    let plugin_id = "demo/img";
    let pdata = data_root(dir.path()).join(data_folder_name(plugin_id));
    fs::create_dir_all(&pdata).unwrap();
    fs::write(pdata.join("ok.png"), PNG_MAGIC).unwrap();

    let local_missing = PluginAction::CopyFile {
        title: "Copy file".to_owned(),
        path: pdata.join("missing.txt").to_string_lossy().into_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&local_missing, false, plugin_id, Some(dir.path()), false),
        Err(Error::NotFound { .. })
    ));

    let local_dir = PluginAction::CopyFile {
        title: "Copy dir".to_owned(),
        path: pdata.to_string_lossy().into_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&local_dir, false, plugin_id, Some(dir.path()), false),
        Err(Error::InvalidArgument { .. })
    ));

    let local_file = PluginAction::CopyFile {
        title: "Copy file".to_owned(),
        path: pdata.join("ok.png").to_string_lossy().into_owned(),
        destructive: false,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    assert!(matches!(
        resolve_row_action(&local_file, false, plugin_id, Some(dir.path()), false),
        Ok(Action::CopyFile(_))
    ));
}
