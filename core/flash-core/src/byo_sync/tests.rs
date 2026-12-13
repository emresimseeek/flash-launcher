//! Hermetic tests for BYO-Folder sync: two-device merge, conflict copy preservation, and path guards.

use crate::encrypted_backup::BackupNote;
use crate::settings::ByoSyncSettings;

use super::envelope::{ByoDataset, ByoSnippetItem, validate_sync_folder};
use super::merge::{list_conflicts, resolve_conflict, sync_folder_once};

fn settings_for(folder: &std::path::Path) -> ByoSyncSettings {
    ByoSyncSettings {
        enabled: true,
        folder: folder.to_string_lossy().into_owned(),
        auto_watch: false,
        settings: true,
        snippets: true,
        quicklinks: true,
        notes: true,
        themes: true,
        ai_commands: true,
    }
}

#[test]
fn two_device_merge_and_concurrent_conflict_preservation() {
    let tmp = flash_testkit::Scratch::new("flash-core", "byo_sync_two_devices");
    let alpha_dir = tmp.path().join("device_a");
    let beta_dir = tmp.path().join("device_b");
    let shared_folder = tmp.path().join("icloud_drive_sync");
    std::fs::create_dir_all(&alpha_dir).unwrap();
    std::fs::create_dir_all(&beta_dir).unwrap();
    std::fs::create_dir_all(&shared_folder).unwrap();

    let cfg = settings_for(&shared_folder);

    // Device A creates a snippet and a note, then syncs to shared folder.
    let mut alpha_ds = ByoDataset::default();
    alpha_ds
        .settings
        .insert("ui.theme".to_owned(), "\"midnight\"".to_owned());
    alpha_ds.snippets.insert(
        "snip-1".to_owned(),
        ByoSnippetItem {
            name: "Greeting".to_owned(),
            keyword: "!hi".to_owned(),
            text: "Hello from A".to_owned(),
            tags: vec!["work".to_owned()],
        },
    );
    alpha_ds.notes.insert(
        "note-1".to_owned(),
        BackupNote {
            id: "note-1".to_owned(),
            title: "Roadmap".to_owned(),
            body: "Initial body".to_owned(),
            pinned: true,
            updated_ms: 1000,
        },
    );
    let alpha_first = sync_folder_once(&alpha_dir, &cfg, &alpha_ds, 1000).unwrap();
    assert_eq!(alpha_first.pushed, 3);
    assert_eq!(alpha_first.pulled, 0);
    assert!(shared_folder.join("flash-sync-v1.json").exists());

    // Device B starts empty, syncs, and receives everything from A.
    let beta_first = sync_folder_once(&beta_dir, &cfg, &ByoDataset::default(), 2000).unwrap();
    assert_eq!(beta_first.pulled, 3);
    assert_eq!(
        beta_first.merged.snippets.get("snip-1").unwrap().text,
        "Hello from A"
    );
    assert_eq!(
        beta_first.merged.notes.get("note-1").unwrap().body,
        "Initial body"
    );

    // Both A and B edit note-1 offline concurrently!
    let mut alpha_edited = alpha_first.merged;
    alpha_edited.notes.get_mut("note-1").unwrap().body = "Edited on Device A".to_owned();
    let mut beta_edited = beta_first.merged;
    beta_edited.notes.get_mut("note-1").unwrap().body = "Edited on Device B".to_owned();

    // Device A syncs at t=3000, Device B syncs at t=4000 -> B wins LWW, A's edit is preserved as conflict!
    let alpha_second = sync_folder_once(&alpha_dir, &cfg, &alpha_edited, 3000).unwrap();
    assert_eq!(alpha_second.pushed, 1);

    let beta_second = sync_folder_once(&beta_dir, &cfg, &beta_edited, 4000).unwrap();
    assert_eq!(beta_second.conflicts_created, 1);
    assert_eq!(beta_second.conflicts_total, 1);
    assert_eq!(
        beta_second.merged.notes.get("note-1").unwrap().body,
        "Edited on Device B"
    );

    let conflicts = list_conflicts(&shared_folder).unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, "notes");
    assert_eq!(conflicts[0].item_id, "note-1");
    assert_eq!(
        conflicts[0]
            .losing_payload
            .get("body")
            .and_then(|v| v.as_str()),
        Some("Edited on Device A")
    );

    // Dismiss conflict cleans up the file.
    let dismissed = resolve_conflict(&shared_folder, &conflicts[0].conflict_id, "dismiss").unwrap();
    assert!(dismissed.is_none());
    assert_eq!(list_conflicts(&shared_folder).unwrap().len(), 0);
}

#[test]
fn path_guard_refuses_empty_and_internal_flash_dirs() {
    let tmp = flash_testkit::Scratch::new("flash-core", "byo_sync_guard");
    let data = tmp.path().join("data");
    std::fs::create_dir_all(data.join("db")).unwrap();
    std::fs::create_dir_all(data.join("backups")).unwrap();

    assert!(validate_sync_folder(std::path::Path::new(""), &data).is_err());
    assert!(validate_sync_folder(&data.join("db"), &data).is_err());
    assert!(validate_sync_folder(&data.join("backups"), &data).is_err());
    assert!(validate_sync_folder(&tmp.path().join("external_sync"), &data).is_ok());
}
