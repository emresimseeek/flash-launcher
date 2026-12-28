//! Unit and integration tests for the in-app Plugin Store.

use std::collections::BTreeSet;

use flash_types::bundle::{BundleKind, encode};
use flash_types::signed_index::{TrustState, certify_key, sign_index, verify};
use flash_types::store::{
    BlobRef, IndexBody, IndexPlugin, IndexPluginParts, IndexVersion, IndexVersionParts, Platform,
    RevokeReason, RevokedEntry,
};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};

use crate::abi::StoreLineKind;
use crate::core::{Core, CoreConfig};
use crate::store::catalog::{
    EntryEligibility, InstalledStoreInfo, StoreCatalog, build_plugin_detail_lines,
    format_store_config_value, is_newer_version, parse_store_config_value, rights_covered,
};
use crate::store::native::{NativeFeatures, find_listed_native, listed_native_entries};
use crate::store::publish::map_submission_error;
use crate::store::source::decode_source_bundle;

#[test]
fn native_table_filters_by_os_and_feature_bits() {
    let all = NativeFeatures {
        integrations: true,
        packages: true,
        onepassword: true,
        bitwarden: true,
        browsers: true,
        text_in_images: true,
        contacts: true,
        calendar: true,
        reminders: true,
        app_notes: true,
    };
    let mac_ids: Vec<&str> = listed_native_entries("macos", all)
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert!(!mac_ids.contains(&"native.translate"));
    assert!(mac_ids.contains(&"native.homebrew"));
    assert!(mac_ids.contains(&"native.contacts"));
    assert!(mac_ids.contains(&"native.calendar"));
    assert!(mac_ids.contains(&"native.reminders"));
    assert!(mac_ids.contains(&"native.apple_notes"));
    assert!(!mac_ids.contains(&"native.winget"));

    let win_ids: Vec<&str> = listed_native_entries("windows", all)
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert!(!win_ids.contains(&"native.translate"));
    assert!(!win_ids.contains(&"native.homebrew"));
    assert!(!win_ids.contains(&"native.contacts"));
    assert!(win_ids.contains(&"native.calendar"));
    assert!(!win_ids.contains(&"native.reminders"));
    assert!(!win_ids.contains(&"native.apple_notes"));
    assert!(win_ids.contains(&"native.winget"));

    let none = NativeFeatures::default();
    assert!(listed_native_entries("macos", none).is_empty());
    assert!(find_listed_native("native.translate", "macos", none).is_none());
}

#[test]
fn idle_core_starts_no_store_worker() {
    let dir = flash_testkit::Scratch::new("store", "idle");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        integrations: true,
        ..CoreConfig::default()
    })
    .unwrap();
    assert!(!core.store_is_worker_running());
    let lines = core.store_detail("store:native.projects").unwrap();
    assert_eq!(lines[0].kind, StoreLineKind::Title);
    assert_eq!(lines[0].text, "Editor Projects");
    assert_eq!(lines[1].kind, StoreLineKind::Byline);
    assert_eq!(lines[1].text, "Built into Flash");
    assert!(!core.store_is_worker_running());
}

#[test]
fn store_config_value_roundtrip_and_validation() {
    let pin = format!("blake3:{}", "a".repeat(64));
    let formatted = format_store_config_value("1.2.3", 4, &pin);
    assert_eq!(
        parse_store_config_value(&formatted),
        Some(("1.2.3".to_owned(), 4, pin))
    );
    assert!(parse_store_config_value("1.2.3+0 blake3:0000").is_none());
    assert!(parse_store_config_value("bad").is_none());
}

#[test]
fn version_precedence_and_rights_coverage() {
    assert!(is_newer_version("1.0.1", 1, "1.0.0", 5));
    assert!(is_newer_version("1.0.0", 2, "1.0.0", 1));
    assert!(!is_newer_version("1.0.0", 1, "1.0.0", 1));
    assert!(!is_newer_version("0.9.9", 9, "1.0.0", 1));

    assert!(rights_covered(
        &["api.example.com".to_owned()],
        &["*.example.com".to_owned()]
    ));
    assert!(!rights_covered(
        &["evil.example.org".to_owned()],
        &["api.example.com".to_owned()]
    ));
}

#[test]
fn signed_index_verify_and_catalog_eligibility() {
    let rng = SystemRandom::new();
    let root_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let root = Ed25519KeyPair::from_pkcs8(root_pkcs8.as_ref()).unwrap();
    let online_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let online = Ed25519KeyPair::from_pkcs8(online_pkcs8.as_ref()).unwrap();

    let now = 1_800_000_000_i64;
    let online_pub: [u8; 32] = online.public_key().as_ref().try_into().unwrap();
    let root_pub: [u8; 32] = root.public_key().as_ref().try_into().unwrap();
    let (cert_bytes, cert_sig) =
        certify_key(&root, 1, &online_pub, now + 86_400 * 30, now).unwrap();

    let v1 = IndexVersion::new(IndexVersionParts {
        version: "1.0.0".to_owned(),
        build: 1,
        api: "1.0".to_owned(),
        package: BlobRef::new("a".repeat(64), 100),
        source: BlobRef::new("b".repeat(64), 100),
        listing: BlobRef::new("c".repeat(64), 50),
        network: vec!["api.example.com".to_owned()],
        permissions: None,
        rollout_percent: 5,
        listed_at: now - 60,
    });
    let plugin = IndexPlugin::new(IndexPluginParts {
        id: "kenny/demo".to_owned(),
        name: "Demo".to_owned(),
        description: "Demo plugin".to_owned(),
        keyword: Some("demo".to_owned()),
        platforms: vec![Platform::Macos, Platform::Windows],
        verified: true,
        unmaintained: false,
        versions: vec![v1],
    });
    let body = IndexBody::new(
        1,
        now + 86_400,
        vec![plugin],
        vec![RevokedEntry::new(
            "bad/plugin".to_owned(),
            None,
            RevokeReason::Malware,
            now,
        )],
    );
    let body_bytes = serde_json::to_vec(&body).unwrap();
    let envelope = sign_index(&cert_bytes, &cert_sig, &online, &body_bytes).unwrap();

    let (verified, trust) = verify(&envelope, &[root_pub], &TrustState::default(), now).unwrap();
    assert_eq!(trust.highest_index_version, 1);

    // Bucket 4 < rolloutPercent 5 -> eligible.
    let cat_in = StoreCatalog::build_from_bytes(
        verified.index_bytes,
        "macos",
        4,
        true,
        &BTreeSet::new(),
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(cat_in.plugins.len(), 1);
    assert!(matches!(
        cat_in.plugins[0].eligibility,
        EntryEligibility::Eligible(_)
    ));

    // Bucket 5 >= rolloutPercent 5 -> not offered.
    let cat_out = StoreCatalog::build_from_bytes(
        verified.index_bytes,
        "macos",
        5,
        true,
        &BTreeSet::new(),
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(cat_out.plugins.is_empty());

    // Detail lines mark added host with STORE_LINE_FLAG_NEW.
    let installed = InstalledStoreInfo {
        version: "0.9.0".to_owned(),
        build: 1,
        network: vec![],
        permissions: flash_types::store::IndexPermissions::default(),
        is_running: false,
        is_disabled: false,
        is_preparing: false,
        is_downloading: false,
    };
    let lines =
        build_plugin_detail_lines(&cat_in.plugins[0], Some(&installed), None, &BTreeSet::new());
    assert!(
        lines
            .iter()
            .any(|l| l.flags == crate::abi::STORE_LINE_FLAG_NEW
                && l.text.contains("api.example.com"))
    );
}

#[test]
fn source_bundle_orders_manifest_and_readme_first() {
    let encoded = encode(
        BundleKind::Source,
        &[
            ("src/index.ts", b"export default 1;\n"),
            ("README.md", b"# Demo\n"),
            ("plugin.json", b"{}\n"),
            ("assets/icon.png", &[0x89, b'P', b'N', b'G', 0xFF]),
        ],
    )
    .unwrap();
    let files = decode_source_bundle(&encoded).unwrap();
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "plugin.json",
            "README.md",
            "assets/icon.png",
            "src/index.ts"
        ]
    );
    assert_eq!(files[0].detail_lines()[0].kind, StoreLineKind::Code);
    assert_eq!(files[2].detail_lines()[0].kind, StoreLineKind::Note);
}

#[test]
fn submission_error_mapping_covers_store_codes() {
    assert!(map_submission_error(429, b"", "a/b", "1.0.0").contains("Too many submissions"));
    let body = br#"{"title":"Forbidden","status":403,"code":"two_factor_required","detail":"2fa"}"#;
    assert!(map_submission_error(403, body, "a/b", "1.0.0").contains("two-factor"));
}

#[test]
fn installed_store_network_comes_from_installed_manifest_not_catalog() {
    let dir = flash_testkit::Scratch::new("store", "installed-rights");
    let pkg_dir = crate::store::install::store_package_dir(dir.path(), "alice/demo");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    std::fs::write(
        pkg_dir.join("plugin.json"),
        r#"{
            "id": "alice/demo",
            "name": "Demo",
            "version": "1.0.0",
            "api": "1.0",
            "keyword": "demo",
            "description": "Demo plugin",
            "author": "alice",
            "permissions": { "network": ["api.example.com"], "files": [] }
        }"#,
    )
    .unwrap();
    std::fs::write(pkg_dir.join("plugin.wasm"), b"\0asm\x0d\0\x01\0").unwrap();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.setting_set(
        "plugins.store",
        r#"{ "alice/demo" = "1.0.0+1 blake3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }"#,
    )
    .unwrap();

    // Load a newer catalog version 2.0.0 that adds a second network host.
    let offered: IndexVersion = serde_json::from_value(serde_json::json!({
        "version": "2.0.0",
        "build": 1,
        "api": "1",
        "rolloutPercent": 100,
        "listedAt": 1_700_000_100,
        "package": { "sha256": "a".repeat(64), "size": 128 },
        "source": { "sha256": "b".repeat(64), "size": 64 },
        "listing": { "sha256": "c".repeat(64), "size": 32 },
        "network": ["api.example.com", "extra.example.com"]
    }))
    .unwrap();
    let plugin = crate::store::catalog::CatalogPlugin {
        id: "alice/demo".to_owned(),
        author: "alice".to_owned(),
        name: "Demo".to_owned(),
        description: "Demo plugin".to_owned(),
        verified: true,
        unmaintained: false,
        eligibility: EntryEligibility::Eligible(offered),
        is_revoked: false,
        is_first_party: false,
    };
    let runtime = core.store.as_ref().unwrap().runtime();
    *crate::sync::lock(&runtime.catalog) = Some(std::sync::Arc::new(StoreCatalog {
        expires_s: i64::MAX,
        plugins: vec![plugin.clone()],
        revoked: Vec::new(),
    }));

    let installed = runtime.installed_store_map();
    let info = installed.get("alice/demo").unwrap();
    assert_eq!(info.network, vec!["api.example.com".to_owned()]);
    assert!(plugin.has_update(info));
    assert!(plugin.update_adds_rights(info));

    let lines = build_plugin_detail_lines(&plugin, Some(info), None, &BTreeSet::new());
    let new_host_line = lines
        .iter()
        .find(|l| l.text.contains("extra.example.com"))
        .unwrap();
    assert_eq!(new_host_line.flags, crate::abi::STORE_LINE_FLAG_NEW);
    let old_host_line = lines
        .iter()
        .find(|l| l.text.contains("api.example.com"))
        .unwrap();
    assert_eq!(old_host_line.flags, 0);
}

#[test]
fn worker_exit_does_not_drop_concurrent_enqueues() {
    let dir = flash_testkit::Scratch::new("store", "worker-wakeup");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let runtime = core.store.as_ref().unwrap().runtime();
    for i in 1..=25u64 {
        {
            let mut st = crate::sync::lock(&runtime.state);
            st.notices.push(crate::store::state::PersistedNotice {
                id: i,
                kind: crate::abi::StoreNoticeKind::CheckStale as u32,
                plugin_id: None,
                plugin_name: None,
                dismissed: false,
                notified: false,
            });
            runtime
                .state_loaded
                .store(true, std::sync::atomic::Ordering::Release);
        }
        runtime.enqueue(crate::store::worker::StoreCommand::DismissNotice { notice_id: i });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !crate::sync::lock(&runtime.state)
            .notices
            .iter()
            .find(|n| n.id == i)
            .is_some_and(|n| n.dismissed)
        {
            assert!(
                std::time::Instant::now() < deadline,
                "worker missed enqueued DismissNotice {i}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[test]
fn detail_lines_dispatches_store_file_and_sub_prefixes() {
    let dir = flash_testkit::Scratch::new("store", "detail-prefix");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let runtime = core.store.as_ref().unwrap().runtime();
    *crate::sync::lock(&runtime.source_files) = Some((
        "alice/demo".to_owned(),
        vec![crate::store::source::SourceFileEntry {
            path: "plugin.json".to_owned(),
            name: "plugin.json".to_owned(),
            folder: String::new(),
            bytes: b"{\"id\":\"alice/demo\"}".to_vec(),
        }],
    ));
    crate::sync::lock(&runtime.state)
        .submissions
        .push(crate::store::state::PersistedSubmission {
            id: 42,
            plugin_id: "alice/demo".to_owned(),
            version: "1.0.0".to_owned(),
            state: "rejected".to_owned(),
            stage: Some("check".to_owned()),
            listed_from: None,
            findings: vec!["plugin.json: bad field".to_owned()],
        });

    let file_lines = core.store_detail("store:file:0").unwrap();
    assert_eq!(file_lines[0].kind, StoreLineKind::Code);
    assert!(file_lines[0].text.contains("alice/demo"));

    let sub_lines = core.store_detail("store:sub:42").unwrap();
    assert_eq!(sub_lines[0].kind, StoreLineKind::Title);
    assert_eq!(sub_lines[0].text, "alice/demo 1.0.0");
    assert_eq!(sub_lines[1].text, "Refused");
}

#[test]
fn store_command_visibility_gates_check_and_publish() {
    let dir = flash_testkit::Scratch::new("store", "cmd-visibility");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let list_ids = || -> Vec<String> {
        crate::test_support::row_actions::command_records(&core.command_list().unwrap())
            .into_iter()
            .map(|r| r[0].clone())
            .collect()
    };

    let initial = list_ids();
    assert!(initial.contains(&"commands:store.open".to_owned()));
    assert!(!initial.contains(&"commands:store.check".to_owned()));
    assert!(!initial.contains(&"commands:store.publish".to_owned()));

    core.setting_set("core.developer_mode", "true").unwrap();
    let dev = list_ids();
    assert!(dev.contains(&"commands:store.publish".to_owned()));
    assert!(!dev.contains(&"commands:store.check".to_owned()));

    core.setting_set(
        "plugins.store",
        r#"{ "alice/demo" = "1.0.0+1 blake3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }"#,
    )
    .unwrap();
    let with_plugin = list_ids();
    assert!(with_plugin.contains(&"commands:store.check".to_owned()));
}

#[test]
fn sha256_validation_blob_cache_rehash_and_package_swap_rollback() {
    use crate::store::fetch::{BlobRequest, fetch_blob, is_valid_sha256_hex, sha256_hex};
    use crate::store::install::commit_staged_package;
    use crate::store::source::{read_cached_blob, write_cached_blob};
    use std::sync::atomic::AtomicBool;

    assert!(!is_valid_sha256_hex("../etc/passwd"));
    assert!(!is_valid_sha256_hex(&"A".repeat(64)));
    assert!(!is_valid_sha256_hex("deadbeef"));
    let payload = b"hello verified blob";
    let digest = sha256_hex(payload);
    assert!(is_valid_sha256_hex(&digest));

    let dir = flash_testkit::Scratch::new("store", "blob-and-swap");
    let cancel = AtomicBool::new(false);
    assert!(
        fetch_blob(
            None,
            None,
            flash_http::ProxyChoice::Direct { auto_only: false },
            "flash-test",
            &BlobRequest {
                expected_sha256: "../escape",
                expected_size: 10,
                max_cap: 100,
            },
            &cancel,
        )
        .is_err()
    );

    write_cached_blob(dir.path(), &digest, payload);
    assert_eq!(
        read_cached_blob(dir.path(), &digest).as_deref(),
        Some(payload.as_slice())
    );
    // Corrupt the cached file with the exact same byte length; re-hash must reject and delete it.
    let cached_path = dir.path().join("store").join("blobs").join(&digest);
    std::fs::write(&cached_path, b"HELLO CORRUPT BLOB!").unwrap();
    assert!(read_cached_blob(dir.path(), &digest).is_none());
    assert!(!cached_path.exists());

    // Rollback-safe package swap restores `.old` if commit fails.
    let target = dir.path().join("plugins").join("store").join("alice_demo");
    let staging = dir.path().join("staging-v2");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(target.join("ver.txt"), b"v1").unwrap();
    std::fs::write(staging.join("ver.txt"), b"v2").unwrap();

    let swap = commit_staged_package(&staging, &target).unwrap();
    assert_eq!(std::fs::read(target.join("ver.txt")).unwrap(), b"v2");
    assert!(target.with_extension("old").exists());
    swap.rollback();
    assert_eq!(std::fs::read(target.join("ver.txt")).unwrap(), b"v1");
    assert!(!target.with_extension("old").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn contacts_native_entry_details_and_install_switch() {
    let dir = flash_testkit::Scratch::new("store", "contacts-install");
    let (sink, rx) = crate::test_support::events::channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        contacts: true,
        events: Some(sink),
        ..CoreConfig::default()
    })
    .unwrap();
    let lines = core.store_detail("store:native.contacts").unwrap();
    assert_eq!(lines[0].kind, StoreLineKind::Title);
    assert_eq!(lines[0].text, "Contacts");
    assert!(lines.iter().any(|l| {
        l.text
            .contains("Reads names, email addresses and phone numbers")
    }));
    assert!(
        lines
            .iter()
            .any(|l| l.text.contains("Asks macOS for access to your contacts"))
    );
    assert_eq!(core.setting_get("contacts.enabled").unwrap(), "false");
    if cfg!(target_os = "macos") {
        use crate::plugin::Plugin;
        let store = core.store.as_ref().unwrap();
        assert_eq!(
            store
                .activate("native.contacts", "", crate::abi::Pick::Primary)
                .unwrap(),
            crate::action::Action::StoreTask("install_native".to_owned())
        );
        let _ = crate::test_support::wait::wait_for(
            &rx,
            |e| matches!(e, crate::test_support::events::Got::Settings(s) if *s == "contacts"),
        );
        assert_eq!(core.setting_get("contacts.enabled").unwrap(), "true");
        assert_eq!(
            store
                .activate("native.contacts", "", crate::abi::Pick::Primary)
                .unwrap(),
            crate::action::Action::FlashCommand("settings:integrations".to_owned())
        );
        assert_eq!(
            store
                .activate("native.contacts", "", crate::abi::Pick::Alternate)
                .unwrap(),
            crate::action::Action::StoreTask("uninstall_native".to_owned())
        );
        let _ = crate::test_support::wait::wait_for(
            &rx,
            |e| matches!(e, crate::test_support::events::Got::Settings(s) if *s == "contacts"),
        );
        assert_eq!(core.setting_get("contacts.enabled").unwrap(), "false");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn reminders_native_entry_details_and_install_switch() {
    let dir = flash_testkit::Scratch::new("store", "reminders-install");
    let (sink, rx) = crate::test_support::events::channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        store: true,
        reminders: true,
        events: Some(sink),
        ..CoreConfig::default()
    })
    .unwrap();
    let lines = core.store_detail("store:native.reminders").unwrap();
    assert_eq!(lines[0].kind, StoreLineKind::Title);
    assert_eq!(lines[0].text, "Reminders");
    assert!(lines.iter().any(|l| {
        l.text
            .contains("Reads your open reminders while Search Reminders is open")
    }));
    assert!(
        lines
            .iter()
            .any(|l| l.text.contains("Asks macOS for access to your reminders"))
    );
    assert_eq!(core.setting_get("reminders.enabled").unwrap(), "false");
    if cfg!(target_os = "macos") {
        use crate::plugin::Plugin;
        let store = core.store.as_ref().unwrap();
        assert_eq!(
            store
                .activate("native.reminders", "", crate::abi::Pick::Primary)
                .unwrap(),
            crate::action::Action::StoreTask("install_native".to_owned())
        );
        let _ = crate::test_support::wait::wait_for(
            &rx,
            |e| matches!(e, crate::test_support::events::Got::Settings(s) if *s == "reminders"),
        );
        assert_eq!(core.setting_get("reminders.enabled").unwrap(), "true");
        assert_eq!(
            store
                .activate("native.reminders", "", crate::abi::Pick::Primary)
                .unwrap(),
            crate::action::Action::FlashCommand("settings:integrations".to_owned())
        );
        assert_eq!(
            store
                .activate("native.reminders", "", crate::abi::Pick::Alternate)
                .unwrap(),
            crate::action::Action::StoreTask("uninstall_native".to_owned())
        );
        let _ = crate::test_support::wait::wait_for(
            &rx,
            |e| matches!(e, crate::test_support::events::Got::Settings(s) if *s == "reminders"),
        );
        assert_eq!(core.setting_get("reminders.enabled").unwrap(), "false");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_notes_native_entry_details_and_install_switch() {
    let dir = flash_testkit::Scratch::new("store", "apple-notes-install");
    let (events, rx) = crate::test_support::events::channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(events),
        store: true,
        app_notes: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let _ = crate::test_support::wait::barrier(&core, &rx);
    let lines = core.store_detail("store:native.apple_notes").unwrap();
    assert_eq!(lines[0].kind, StoreLineKind::Title);
    assert_eq!(lines[0].text, "Apple Notes");
    assert!(lines.iter().any(|l| {
        l.text
            .contains("Reads note titles and folders while Search Apple Notes is open")
    }));
    assert!(
        lines
            .iter()
            .any(|l| l.text.contains("Asks macOS to let Flash control Notes"))
    );
    assert_eq!(core.setting_get("app_notes.enabled").unwrap(), "false");
    if cfg!(target_os = "macos") {
        use crate::plugin::Plugin;
        let store = core.store.as_ref().unwrap();
        assert_eq!(
            store
                .activate("native.apple_notes", "", crate::abi::Pick::Primary)
                .unwrap(),
            crate::action::Action::StoreTask("install_native".to_owned())
        );
        let _ = crate::test_support::wait::wait_for(
            &rx,
            |e| matches!(e, crate::test_support::events::Got::Settings(s) if *s == "app_notes"),
        );
        assert_eq!(core.setting_get("app_notes.enabled").unwrap(), "true");
        assert_eq!(
            store
                .activate("native.apple_notes", "", crate::abi::Pick::Primary)
                .unwrap(),
            crate::action::Action::FlashCommand("settings:integrations".to_owned())
        );
        assert_eq!(
            store
                .activate("native.apple_notes", "", crate::abi::Pick::Alternate)
                .unwrap(),
            crate::action::Action::StoreTask("uninstall_native".to_owned())
        );
        let _ = crate::test_support::wait::wait_for(
            &rx,
            |e| matches!(e, crate::test_support::events::Got::Settings(s) if *s == "app_notes"),
        );
        assert_eq!(core.setting_get("app_notes.enabled").unwrap(), "false");
    }
}

#[test]
fn this_build_store_root_key_is_valid_when_given() {
    if let Some(hex) = crate::store::fetch::BUILD_STORE_ROOT_KEY {
        assert!(
            flash_types::store::decode_hex_fixed::<32>(hex).is_some(),
            "FLASH_STORE_ROOT_KEY must be 64 lowercase hex characters"
        );
    }
}

#[test]
fn store_scope_search_answers_via_search_worker() {
    let dir = flash_testkit::Scratch::new("store", "scope-search");
    let (events, rx) = crate::test_support::events::channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(events),
        store: true,
        integrations: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let _ = crate::test_support::wait::barrier(&core, &rx);
    let q = core
        .search(&crate::search::SearchRequest {
            text: "",
            scope: crate::abi::Scope::Store,
            offset: 0,
            limit: 50,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let got = crate::test_support::wait::wait_for(
        &rx,
        |e| matches!(e, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q),
    );
    let crate::test_support::events::Got::Results { titles, .. } = got else {
        unreachable!();
    };
    assert!(
        titles.iter().any(|t| t == "Editor Projects"),
        "Scope::Store search must return StorePlugin rows, got {titles:?}"
    );
}

fn write_signed_icon_fixture(fixture_dir: &std::path::Path, png_bytes: &[u8]) -> (String, String) {
    let blobs_dir = fixture_dir.join("store").join("blobs");
    std::fs::create_dir_all(&blobs_dir).unwrap();
    let icon_sha = crate::store::fetch::sha256_hex(png_bytes);
    std::fs::write(blobs_dir.join(&icon_sha), png_bytes).unwrap();

    let rng = SystemRandom::new();
    let root_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let root = Ed25519KeyPair::from_pkcs8(root_pkcs8.as_ref()).unwrap();
    let online_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let online = Ed25519KeyPair::from_pkcs8(online_pkcs8.as_ref()).unwrap();

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .cast_signed();
    let online_pub: [u8; 32] = online.public_key().as_ref().try_into().unwrap();
    let root_pub: [u8; 32] = root.public_key().as_ref().try_into().unwrap();
    let root_hex = flash_types::store::encode_hex_lower(&root_pub);
    let (cert_bytes, cert_sig) =
        certify_key(&root, 1, &online_pub, now + 86_400 * 30, now).unwrap();

    let v1 = IndexVersion::new(IndexVersionParts {
        version: "1.0.0".to_owned(),
        build: 1,
        api: "1.0".to_owned(),
        package: BlobRef::new("a".repeat(64), 100),
        source: BlobRef::new("b".repeat(64), 100),
        listing: BlobRef::new("c".repeat(64), 50),
        network: Vec::new(),
        permissions: None,
        rollout_percent: 100,
        listed_at: now - 60,
    })
    .with_icon(Some(BlobRef::new(icon_sha.clone(), png_bytes.len() as u64)));

    let plugin = IndexPlugin::new(IndexPluginParts {
        id: "community/icon-demo".to_owned(),
        name: "Icon Demo".to_owned(),
        description: "Community plugin with signed icon".to_owned(),
        keyword: Some("icondemo".to_owned()),
        platforms: vec![Platform::Macos, Platform::Windows, Platform::Linux],
        verified: true,
        unmaintained: false,
        versions: vec![v1],
    });
    let body = IndexBody::new(1, now + 86_400, vec![plugin], Vec::new());
    let body_bytes = serde_json::to_vec(&body).unwrap();
    let envelope = sign_index(&cert_bytes, &cert_sig, &online, &body_bytes).unwrap();
    std::fs::write(fixture_dir.join("store").join("index"), &envelope).unwrap();
    (icon_sha, root_hex)
}

fn wait_for_store_icon(store: &crate::store::StorePlugin, plugin_id: &str, expected: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if store
            .build_store_scope_rows()
            .iter()
            .any(|r| r.stable_id == plugin_id && r.icon_key == expected)
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn store_icon_fetched_from_index_cached_and_hydrated_across_restart() {
    let dir = flash_testkit::Scratch::new("store", "icon-fetch-restart");
    let fixture_dir = dir.path().join("fixture");
    let png_bytes = [
        0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 0, 0, 0, 13, b'I', b'H', b'D', b'R',
    ];
    let (icon_sha, root_hex) = write_signed_icon_fixture(&fixture_dir, &png_bytes);

    let data_dir = dir.path().join("data");
    let expected_cached = data_dir
        .join("store")
        .join("icons")
        .join(format!("{icon_sha}.png"));
    let expected_icon_key = format!("storeicon:path:{}", expected_cached.display());

    // First run: OpenScope fetches the signed index and caches the icon PNG on disk.
    {
        let (events, rx) = crate::test_support::events::channel_sink();
        let core = Core::new(CoreConfig {
            data_dir: data_dir.clone(),
            events: Some(events),
            store: true,
            ..CoreConfig::default()
        })
        .unwrap();
        let _ = crate::test_support::wait::barrier(&core, &rx);
        let store = core.store.as_ref().unwrap();
        store
            .test_set_source(fixture_dir.to_str().unwrap(), &root_hex)
            .unwrap();
        store.on_scope_shown(crate::abi::Scope::Store, "");
        wait_for_store_icon(store, "community/icon-demo", &expected_icon_key);
        assert!(
            expected_cached.is_file(),
            "cached icon PNG must exist on disk"
        );
        let rows = store.build_store_scope_rows();
        let row = rows
            .iter()
            .find(|r| r.stable_id == "community/icon-demo")
            .expect("community/icon-demo row present");
        assert_eq!(row.icon_key, expected_icon_key);
    }

    // Second run (simulated restart, fixture blob removed): hydrates icon path from disk cache.
    std::fs::remove_file(fixture_dir.join("store").join("blobs").join(&icon_sha)).unwrap();
    {
        let (events, rx) = crate::test_support::events::channel_sink();
        let core = Core::new(CoreConfig {
            data_dir,
            events: Some(events),
            store: true,
            ..CoreConfig::default()
        })
        .unwrap();
        let _ = crate::test_support::wait::barrier(&core, &rx);
        let store = core.store.as_ref().unwrap();
        store
            .test_set_source(fixture_dir.to_str().unwrap(), &root_hex)
            .unwrap();
        store.on_scope_shown(crate::abi::Scope::Store, "");
        wait_for_store_icon(store, "community/icon-demo", &expected_icon_key);
        let rows = store.build_store_scope_rows();
        let row = rows
            .iter()
            .find(|r| r.stable_id == "community/icon-demo")
            .expect("community/icon-demo row present after restart");
        assert_eq!(row.icon_key, expected_icon_key);
    }
}

#[test]
fn store_icon_hydrated_from_installed_plugin_folder_when_index_omits_icon() {
    let dir = flash_testkit::Scratch::new("store", "icon-installed-hydrate");
    let data_dir = dir.path().join("data");
    let pkg_dir = crate::store::install::store_package_dir(&data_dir, "flash/github");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    let png_bytes = [
        0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 0, 0, 0, 13, b'I', b'H', b'D', b'R',
    ];
    let icon_file = pkg_dir.join("icon.png");
    std::fs::write(&icon_file, png_bytes).unwrap();

    assert_eq!(
        crate::store::install::installed_plugin_icon_path(&data_dir, "flash/github"),
        Some(icon_file)
    );
    // Corrupt non-PNG file is rejected.
    let bad_dir = crate::store::install::store_package_dir(&data_dir, "flash/bad");
    std::fs::create_dir_all(&bad_dir).unwrap();
    std::fs::write(bad_dir.join("icon.png"), b"not a png").unwrap();
    assert_eq!(
        crate::store::install::installed_plugin_icon_path(&data_dir, "flash/bad"),
        None
    );
}

#[test]
fn linux_catalog_offers_linux_and_unrestricted_wasm_only() {
    let now = 1_764_460_800_i64;
    let make_plugin = |id: &str, name: &str, platforms: Vec<Platform>| {
        IndexPlugin::new(IndexPluginParts {
            id: id.to_owned(),
            name: name.to_owned(),
            description: "Store plugin".to_owned(),
            keyword: None,
            platforms,
            verified: true,
            unmaintained: false,
            versions: vec![IndexVersion::new(IndexVersionParts {
                version: "1.0.0".to_owned(),
                build: 1,
                api: "1.0".to_owned(),
                package: BlobRef::new("a".repeat(64), 100),
                source: BlobRef::new("b".repeat(64), 100),
                listing: BlobRef::new("c".repeat(64), 50),
                network: Vec::new(),
                permissions: None,
                rollout_percent: 100,
                listed_at: now - 60,
            })],
        })
    };
    let body = IndexBody::new(
        1,
        now + 86_400,
        vec![
            make_plugin("acme/linux-only", "Linux Only", vec![Platform::Linux]),
            make_plugin("acme/wasm-any", "Wasm Any", Vec::new()),
            make_plugin("acme/mac-only", "Mac Only", vec![Platform::Macos]),
            make_plugin(
                "acme/mac-win",
                "Mac Win",
                vec![Platform::Macos, Platform::Windows],
            ),
        ],
        Vec::new(),
    );
    let bytes = serde_json::to_vec(&body).unwrap();
    let linux_ids: Vec<String> = StoreCatalog::build_from_bytes(
        &bytes,
        "linux",
        0,
        true,
        &BTreeSet::new(),
        &BTreeSet::new(),
    )
    .unwrap()
    .plugins
    .into_iter()
    .map(|p| p.id)
    .collect();
    assert_eq!(
        linux_ids,
        vec!["acme/linux-only", "acme/mac-win", "acme/wasm-any"]
    );

    let mac_ids: Vec<String> = StoreCatalog::build_from_bytes(
        &bytes,
        "macos",
        0,
        true,
        &BTreeSet::new(),
        &BTreeSet::new(),
    )
    .unwrap()
    .plugins
    .into_iter()
    .map(|p| p.id)
    .collect();
    assert_eq!(mac_ids, vec!["acme/mac-only", "acme/mac-win"]);
}
