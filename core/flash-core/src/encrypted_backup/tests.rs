//! Hermetic tests for encrypted `.flashbackup` archives, PBKDF2+ChaCha20-Poly1305 crypto,
//! retention rotation, and battery-aware scheduling.

use flash_plugin_host::SecretString;

use crate::export::BackupSnippet;
use crate::settings::BackupSettings;

use super::archive::{
    BackupNote, EncryptedBackupPayload, list_backups, open_backup_json_with_min_iterations,
    seal_backup_json_with_iterations, write_backup_atomic,
};
use super::scheduler::{BackupDueDecision, BackupScheduler, is_backup_due};

const TEST_ITERS: u32 = 1_000;

fn sample_payload() -> EncryptedBackupPayload {
    EncryptedBackupPayload {
        config_toml: "[core]\nlearning = true\n".to_owned(),
        snippets: vec![BackupSnippet {
            id: 1,
            name: "Signature".to_owned(),
            keyword: "!sig".to_owned(),
            text: "Best regards".to_owned(),
            tags: vec!["email".to_owned()],
        }],
        quicklinks: Vec::new(),
        quicklink_seeds: Vec::new(),
        notes: vec![BackupNote {
            id: "n1".to_owned(),
            title: "Plan".to_owned(),
            body: "Ship v0.2.0".to_owned(),
            pinned: true,
            updated_ms: 1_700_000_000_000,
        }],
        tasks: Vec::new(),
        custom_themes: Vec::new(),
        ai_commands: Vec::new(),
        focus_categories: Vec::new(),
    }
}

#[test]
fn encrypted_backup_roundtrip_and_wrong_passphrase_rejected() {
    let payload = sample_payload();
    let pass = SecretString::from_text("correct-horse-battery-staple");
    let json =
        seal_backup_json_with_iterations(&payload, &pass, 1_700_000_000_000, "0.2.0", TEST_ITERS)
            .expect("seal should succeed");

    assert!(
        !json.contains("Best regards"),
        "plaintext snippet must not leak"
    );
    assert!(
        !json.contains("Ship v0.2.0"),
        "plaintext note must not leak"
    );

    let (env, opened) =
        open_backup_json_with_min_iterations(json.as_bytes(), &pass, TEST_ITERS).unwrap();
    assert_eq!(env.meta.snippets, 1);
    assert_eq!(env.meta.notes, 1);
    assert_eq!(opened, payload);

    let wrong = SecretString::from_text("wrong-passphrase-123");
    assert!(open_backup_json_with_min_iterations(json.as_bytes(), &wrong, TEST_ITERS).is_err());

    // Tampering with unencrypted envelope metadata breaks AAD authentication.
    let tampered = json.replace("\"snippets\": 1", "\"snippets\": 99");
    assert!(open_backup_json_with_min_iterations(tampered.as_bytes(), &pass, TEST_ITERS).is_err());
}

#[test]
fn retention_rotation_keeps_last_n_files() {
    let tmp = flash_testkit::Scratch::new("flash-core", "encrypted_backup_rotation");
    let dir = tmp.path().join("scheduled");
    let payload = sample_payload();
    let pass = SecretString::from_text("super-secret-backup-key");

    for idx in 0_i64..5 {
        let ts = 1_700_000_000_000 + idx * 60_000;
        let json =
            seal_backup_json_with_iterations(&payload, &pass, ts, "0.2.0", TEST_ITERS).unwrap();
        write_backup_atomic(&dir, ts, &json, 3).unwrap();
    }
    let listed = list_backups(&dir).unwrap();
    assert_eq!(listed.len(), 3, "keep_last_n=3 must prune oldest two");
    assert!(listed[0].created_ms > listed[1].created_ms);
    assert!(listed[1].created_ms > listed[2].created_ms);
}

#[test]
fn scheduler_respects_cadence_and_skip_on_battery() {
    let tmp = flash_testkit::Scratch::new("flash-core", "encrypted_backup_sched");
    let sched = BackupScheduler::new(tmp.path().to_path_buf());
    let mut cfg = BackupSettings {
        enabled: true,
        schedule: "daily".to_owned(),
        directory: String::new(),
        keep_last_n: 7,
        skip_on_battery: true,
    };
    let t0 = 1_700_000_000_000_i64;
    assert_eq!(sched.check_due(&cfg, t0), BackupDueDecision::Due);

    sched.set_on_battery(true);
    assert_eq!(
        sched.check_due(&cfg, t0),
        BackupDueDecision::DeferredOnBattery
    );

    cfg.skip_on_battery = false;
    assert_eq!(sched.check_due(&cfg, t0), BackupDueDecision::Due);

    sched
        .record_completed(t0, &tmp.path().join("flash-backup-test.flashbackup"))
        .unwrap();
    assert_eq!(
        sched.check_due(&cfg, t0 + 3_600_000),
        BackupDueDecision::NotDue
    );
    assert_eq!(
        sched.check_due(&cfg, t0 + 86_400_000),
        BackupDueDecision::Due
    );

    assert!(!is_backup_due(t0 + 86_400_000, t0, "weekly"));
    assert!(is_backup_due(t0 + 7 * 86_400_000, t0, "weekly"));
    assert!(!is_backup_due(t0 + 7 * 86_400_000, t0, "monthly"));
    assert!(is_backup_due(t0 + 30 * 86_400_000, t0, "monthly"));
    assert!(!is_backup_due(t0 + 100 * 86_400_000, t0, "off"));
}
