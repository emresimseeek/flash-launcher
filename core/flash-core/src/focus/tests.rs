//! Unit tests for Flash Focus Block/Allow sessions, snooze policy, restore list, and JSON categories.

use std::sync::Arc;

use crate::clock::CoreClock;

use super::state::{FocusCategory, FocusStatus};
use super::{FocusService, FocusStatePayload};

#[test]
fn focus_block_allow_snooze_pause_and_restore_lifecycle() {
    let clock = Arc::new(CoreClock::fixed(1_000_000));
    let svc = FocusService::new(Arc::clone(&clock));

    // Idle blocks nothing.
    let res: serde_json::Value = serde_json::from_str(
        &svc.handle_command_json(r#"{"op":"should_block","app_id":"com.tinyspeck.slackmacgap"}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(res["blocked"], false);

    // Start default Social & Distractions (Block mode) for 25 min.
    let started: FocusStatePayload = serde_json::from_str(
        &svc.handle_command_json(
            r#"{"op":"start","category_id":"social-distractions","duration_min":25}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(started.status, FocusStatus::Active);
    assert_eq!(started.remaining_seconds, 25 * 60);

    // Slack is blocked; Flash & Finder are never blocked.
    let check = |app: &str| -> bool {
        let v: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(&format!(r#"{{"op":"should_block","app_id":"{app}"}}"#))
                .unwrap(),
        )
        .unwrap();
        v["blocked"].as_bool().unwrap()
    };
    assert!(check("com.tinyspeck.slackmacgap"));
    assert!(!check("app.flashlauncher.flash"));
    assert!(!check("com.apple.finder"));

    // Push terminated app twice (deduped).
    svc.handle_command_json(
        r#"{"op":"push_terminated","app_id":"com.tinyspeck.slackmacgap","name":"Slack"}"#,
    )
    .unwrap();
    svc.handle_command_json(
        r#"{"op":"push_terminated","app_id":"COM.TINYSPECK.SLACKMACGAP","name":"Slack"}"#,
    )
    .unwrap();

    // Snooze pauses blocking until snooze expires.
    let snoozed: FocusStatePayload = serde_json::from_str(
        &svc.handle_command_json(r#"{"op":"snooze","minutes":3}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(snoozed.status, FocusStatus::Snoozed);
    assert!(!check("com.tinyspeck.slackmacgap"));

    // Complete returns deduplicated restore list.
    let done: serde_json::Value =
        serde_json::from_str(&svc.handle_command_json(r#"{"op":"complete"}"#).unwrap()).unwrap();
    assert_eq!(done["restoreApps"].as_array().unwrap().len(), 1);
    assert_eq!(
        done["restoreApps"][0]["app_id"],
        "com.tinyspeck.slackmacgap"
    );
}

#[test]
fn strict_no_snooze_refuses_snooze_and_categories_roundtrip_json() {
    let clock = Arc::new(CoreClock::fixed(2_000_000));
    let svc = FocusService::new(clock);
    svc.handle_command_json(
        r#"{"op":"start","name":"Deep","mode":"allow","apps":["com.apple.dt.Xcode"],"snooze_policy":"none","duration_min":30}"#,
    )
    .unwrap();
    assert!(svc.handle_command_json(r#"{"op":"snooze"}"#).is_err());

    // Allow mode blocks unlisted apps and allows listed + system apps.
    let check = |app: &str| -> bool {
        let v: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(&format!(r#"{{"op":"should_block","app_id":"{app}"}}"#))
                .unwrap(),
        )
        .unwrap();
        v["blocked"].as_bool().unwrap()
    };
    assert!(!check("com.apple.dt.Xcode"));
    assert!(check("com.apple.Safari"));

    // Export & re-import categories JSON.
    let exp: serde_json::Value = serde_json::from_str(
        &svc.handle_command_json(r#"{"op":"categories_export"}"#)
            .unwrap(),
    )
    .unwrap();
    let json_str = exp["json"].as_str().unwrap();
    let imp_cmd = serde_json::json!({
        "op": "categories_import",
        "json": json_str,
        "replace": true
    })
    .to_string();
    let imported: Vec<FocusCategory> =
        serde_json::from_str(&svc.handle_command_json(&imp_cmd).unwrap()).unwrap();
    assert_eq!(imported.len(), 3);
}
