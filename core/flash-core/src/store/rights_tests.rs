//! Tests for the signed non-network permissions of a store listing: the package check at install,
//! the update rule, and the store detail's "Asks for" lines.

use std::collections::BTreeSet;

use flash_types::store::{IndexPermissions, IndexPermissionsParts, IndexVersion};

use crate::abi::{STORE_LINE_FLAG_NEW, StoreLineKind};
use crate::store::catalog::{
    CatalogPlugin, EntryEligibility, InstalledStoreInfo, build_plugin_detail_lines,
};
use crate::store::install::{store_staging_root, verify_and_stage_package};
use crate::store::test_package::{PLUGIN_ID, listed_version, package_bundle};

const MISMATCH: &str = "The package doesn't match its listing.";
const NETWORK_AND_DATA: &str = r#"{"network":["api.example.com"],"data":["notes:read"]}"#;

fn data_permission(names: &[&str]) -> IndexPermissions {
    IndexPermissions::new(IndexPermissionsParts {
        data: names.iter().map(|n| (*n).to_owned()).collect(),
        ..IndexPermissionsParts::default()
    })
}

fn staging_entries(data_dir: &std::path::Path) -> usize {
    std::fs::read_dir(store_staging_root(data_dir)).map_or(0, Iterator::count)
}

#[test]
fn a_package_matching_its_signed_permissions_is_staged() {
    let dir = flash_testkit::Scratch::new("store", "signed-perms-match");
    let bundle = package_bundle("2.0.0", NETWORK_AND_DATA);
    let version = listed_version(
        "2.0.0",
        &bundle,
        &["api.example.com"],
        Some(data_permission(&["notes:read"])),
    );
    let staged = verify_and_stage_package(dir.path(), PLUGIN_ID, &version, &bundle).unwrap();
    assert!(staged.staging_dir.join("plugin.json").is_file());
}

#[test]
fn a_package_differing_from_its_signed_permissions_is_refused() {
    let dir = flash_testkit::Scratch::new("store", "signed-perms-mismatch");
    let bundle = package_bundle("2.0.0", NETWORK_AND_DATA);
    for signed in [
        IndexPermissions::default(),
        data_permission(&["notes:read", "notes:write"]),
        IndexPermissions::new(IndexPermissionsParts {
            system: vec!["apps".to_owned()],
            data: vec!["notes:read".to_owned()],
            ..IndexPermissionsParts::default()
        }),
    ] {
        let version = listed_version("2.0.0", &bundle, &["api.example.com"], Some(signed));
        assert_eq!(
            verify_and_stage_package(dir.path(), PLUGIN_ID, &version, &bundle).unwrap_err(),
            MISMATCH
        );
    }
    assert_eq!(staging_entries(dir.path()), 0);
}

#[test]
fn a_listing_without_signed_permissions_checks_only_the_network() {
    let dir = flash_testkit::Scratch::new("store", "unsigned-perms");
    let bundle = package_bundle("2.0.0", NETWORK_AND_DATA);
    let same_hosts = listed_version("2.0.0", &bundle, &["api.example.com"], None);
    assert!(verify_and_stage_package(dir.path(), PLUGIN_ID, &same_hosts, &bundle).is_ok());
    let other_hosts = listed_version("2.0.0", &bundle, &["other.example.com"], None);
    assert_eq!(
        verify_and_stage_package(dir.path(), PLUGIN_ID, &other_hosts, &bundle).unwrap_err(),
        MISMATCH
    );
}

fn catalog_entry(offered: IndexVersion) -> CatalogPlugin {
    CatalogPlugin {
        id: PLUGIN_ID.to_owned(),
        author: "alice".to_owned(),
        name: "Demo".to_owned(),
        description: "Demo plugin".to_owned(),
        verified: false,
        unmaintained: false,
        eligibility: EntryEligibility::Eligible(offered),
        is_revoked: false,
        is_first_party: false,
    }
}

fn installed(permissions: IndexPermissions) -> InstalledStoreInfo {
    InstalledStoreInfo {
        version: "1.0.0".to_owned(),
        build: 1,
        network: vec!["api.example.com".to_owned()],
        permissions,
        is_running: false,
        is_disabled: false,
        is_preparing: false,
        is_downloading: false,
    }
}

fn offered(permissions: Option<IndexPermissions>) -> CatalogPlugin {
    let bundle = package_bundle("2.0.0", NETWORK_AND_DATA);
    catalog_entry(listed_version(
        "2.0.0",
        &bundle,
        &["api.example.com"],
        permissions,
    ))
}

#[test]
fn an_update_adding_a_signed_data_or_system_permission_adds_rights() {
    let base = installed(data_permission(&["notes:read"]));
    assert!(
        offered(Some(data_permission(&["notes:read", "tasks:write"]))).update_adds_rights(&base)
    );
    let with_system = IndexPermissions::new(IndexPermissionsParts {
        system: vec!["clipboard".to_owned()],
        data: vec!["notes:read".to_owned()],
        ..IndexPermissionsParts::default()
    });
    assert!(offered(Some(with_system)).update_adds_rights(&base));
}

#[test]
fn an_update_keeping_or_dropping_signed_permissions_adds_no_rights() {
    let base = installed(data_permission(&["notes:read", "tasks:read"]));
    assert!(!offered(Some(data_permission(&["notes:read"]))).update_adds_rights(&base));
    assert!(
        !offered(Some(data_permission(&["tasks:read", "notes:read"]))).update_adds_rights(&base)
    );
    assert!(!offered(None).update_adds_rights(&base));
}

fn rights_lines(plugin: &CatalogPlugin, info: Option<&InstalledStoreInfo>) -> Vec<(u32, String)> {
    let lines = build_plugin_detail_lines(plugin, info, None, &BTreeSet::new());
    let start = lines
        .iter()
        .position(|l| l.kind == StoreLineKind::Heading && l.text == "Asks for")
        .unwrap();
    lines[start + 1..]
        .iter()
        .take_while(|l| matches!(l.kind, StoreLineKind::Item | StoreLineKind::ItemNone))
        .map(|l| (l.flags, l.text.clone()))
        .collect()
}

#[test]
fn the_detail_without_signed_permissions_lists_network_only() {
    let base = installed(IndexPermissions::default());
    assert_eq!(
        rights_lines(&offered(None), Some(&base)),
        vec![
            (0, "Network: api.example.com".to_owned()),
            (0, "Storage for its own settings".to_owned()),
            (0, "No files or folders".to_owned()),
        ]
    );
}

#[test]
fn the_detail_lists_every_signed_permission_and_marks_the_new_ones() {
    let signed = IndexPermissions::new(IndexPermissionsParts {
        input: vec!["selection".to_owned()],
        measure: true,
        loopback: vec!["127.0.0.1:11434".to_owned()],
        lan: vec!["nas.local:8080".to_owned()],
        system: vec!["apps".to_owned()],
        data: vec!["notes:read".to_owned(), "tasks:write".to_owned()],
        ..IndexPermissionsParts::default()
    });
    let base = installed(data_permission(&["notes:read"]));
    assert_eq!(
        rights_lines(&offered(Some(signed)), Some(&base)),
        vec![
            (0, "Network: api.example.com".to_owned()),
            (
                STORE_LINE_FLAG_NEW,
                "New: Local network (this device): 127.0.0.1:11434".to_owned()
            ),
            (
                STORE_LINE_FLAG_NEW,
                "New: Local network (LAN): nas.local:8080".to_owned()
            ),
            (
                STORE_LINE_FLAG_NEW,
                "New: System: List installed apps".to_owned()
            ),
            (0, "Data: Read your Flash notes".to_owned()),
            (
                STORE_LINE_FLAG_NEW,
                "New: Data: Create, edit, toggle, and delete your Flash tasks".to_owned()
            ),
            (
                STORE_LINE_FLAG_NEW,
                "New: Reads: the text you select".to_owned()
            ),
            (
                STORE_LINE_FLAG_NEW,
                "New: Measures: your internet speed, using data on your plan".to_owned()
            ),
            (0, "Storage for its own settings".to_owned()),
            (0, "No files or folders".to_owned()),
        ]
    );
}

#[test]
fn the_detail_lists_declared_files_instead_of_claiming_none() {
    let signed = IndexPermissions::new(IndexPermissionsParts {
        files: vec!["~/Pictures".to_owned()],
        ..IndexPermissionsParts::default()
    });
    assert_eq!(
        rights_lines(&offered(Some(signed)), None),
        vec![
            (0, "Network: api.example.com".to_owned()),
            (0, "Storage for its own settings".to_owned()),
            (0, "Files: ~/Pictures".to_owned()),
        ]
    );
}
