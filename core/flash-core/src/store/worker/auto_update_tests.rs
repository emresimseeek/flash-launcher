//! Automatic store updates never widen what an installed plugin may reach; one the user starts
//! may.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use super::{StoreCommand, StoreRuntime};
use crate::core::{Core, CoreConfig};
use crate::store::catalog::{CatalogPlugin, EntryEligibility, StoreCatalog};
use crate::store::fetch::{StoreFixtureSource, sha256_hex};
use crate::store::install::{store_package_dir, store_staging_root};
use crate::store::test_package::{PLUGIN_ID, listed_version, package_bundle};
use crate::sync::lock;

const INSTALLED_PERMISSIONS: &str = r#"{"network":["api.example.com"]}"#;

/// A core with `PLUGIN_ID` 1.0.0 installed and a catalog offering 2.0.0 whose package declares
/// `offered_permissions`, served from a fixture folder under `dir`.
fn core_offering_update(dir: &Path, offered_permissions: &str) -> (Core, Vec<u8>) {
    let data_dir = dir.join("data");
    let pkg_dir = store_package_dir(&data_dir, PLUGIN_ID);
    std::fs::create_dir_all(&pkg_dir).unwrap();
    std::fs::write(
        pkg_dir.join("plugin.json"),
        format!(
            r#"{{"id":"{PLUGIN_ID}","name":"Demo","version":"1.0.0","api":"1.0","icon":"icon.png","permissions":{INSTALLED_PERMISSIONS}}}"#
        ),
    )
    .unwrap();
    std::fs::write(pkg_dir.join("plugin.wasm"), b"\0asm\x0d\0\x01\0").unwrap();
    // A real install writes `[plugins.store]` as a table, which the next install edits in place.
    std::fs::write(
        data_dir.join(crate::settings::CONFIG_FILE),
        format!(
            "[plugins.store]\n\"{PLUGIN_ID}\" = \"1.0.0+1 blake3:{}\"\n",
            "a".repeat(64)
        ),
    )
    .unwrap();
    let core = Core::new(CoreConfig {
        data_dir,
        store: true,
        ..CoreConfig::default()
    })
    .unwrap();

    let bundle = package_bundle("2.0.0", offered_permissions);
    let fixture = dir.join("fixture");
    let blobs = fixture.join("store").join("blobs");
    std::fs::create_dir_all(&blobs).unwrap();
    std::fs::write(blobs.join(sha256_hex(&bundle)), &bundle).unwrap();
    let runtime = runtime_of(&core);
    *lock(&runtime.fixture) = Some(StoreFixtureSource {
        folder: fixture,
        root_key: [0; 32],
    });
    let catalog = StoreCatalog {
        expires_s: i64::MAX,
        plugins: vec![CatalogPlugin {
            id: PLUGIN_ID.to_owned(),
            author: "alice".to_owned(),
            name: "Demo".to_owned(),
            description: "Demo plugin".to_owned(),
            verified: false,
            unmaintained: false,
            eligibility: EntryEligibility::Eligible(listed_version(
                "2.0.0",
                &bundle,
                &["api.example.com"],
                None,
            )),
            is_revoked: false,
            is_first_party: false,
        }],
        revoked: Vec::new(),
    };
    *lock(&runtime.catalog) = Some(Arc::new(catalog));
    (core, bundle)
}

fn runtime_of(core: &Core) -> &Arc<StoreRuntime> {
    core.store.as_ref().unwrap().runtime()
}

fn auto_update(runtime: &StoreRuntime) {
    let catalog = lock(&runtime.catalog).clone().unwrap();
    runtime.apply_auto_updates(&catalog);
}

fn installed_version(runtime: &StoreRuntime) -> String {
    runtime
        .installed_store_map()
        .get(PLUGIN_ID)
        .unwrap()
        .version
        .clone()
}

#[test]
fn an_automatic_update_that_keeps_the_permissions_is_installed() {
    let dir = flash_testkit::Scratch::new("store", "auto-update-same");
    let (core, _) = core_offering_update(dir.path(), INSTALLED_PERMISSIONS);
    let runtime = runtime_of(&core);
    auto_update(runtime);
    assert_eq!(
        lock(&runtime.status_line).as_str(),
        "Flash will tell you if the store removes this plugin."
    );
    assert_eq!(installed_version(runtime), "2.0.0");
}

#[test]
fn an_automatic_update_adding_a_data_permission_waits_for_the_user() {
    let dir = flash_testkit::Scratch::new("store", "auto-update-wider");
    let wider = r#"{"network":["api.example.com"],"data":["notes:read"]}"#;
    let (core, bundle) = core_offering_update(dir.path(), wider);
    let runtime = runtime_of(&core);

    auto_update(runtime);
    assert_eq!(installed_version(runtime), "1.0.0");
    assert_eq!(
        runtime
            .installed_store_map()
            .get(PLUGIN_ID)
            .unwrap()
            .permissions
            .data,
        Vec::<String>::new()
    );
    let staging = store_staging_root(&runtime.data_dir);
    assert_eq!(std::fs::read_dir(&staging).map_or(0, Iterator::count), 0);
    let catalog = lock(&runtime.catalog).clone().unwrap();
    let info = runtime.installed_store_map();
    let entry = catalog.find(PLUGIN_ID).unwrap();
    assert_eq!(
        entry.accessory(info.get(PLUGIN_ID), &BTreeSet::new()),
        "Update"
    );

    // The held version is not fetched again on the next check.
    let blob = dir
        .path()
        .join("fixture")
        .join("store")
        .join("blobs")
        .join(sha256_hex(&bundle));
    std::fs::remove_file(&blob).unwrap();
    auto_update(runtime);
    assert_eq!(lock(&runtime.status_line).as_str(), "");

    std::fs::write(&blob, &bundle).unwrap();
    runtime.handle_command(StoreCommand::InstallPlugin {
        id: PLUGIN_ID.to_owned(),
    });
    assert_eq!(installed_version(runtime), "2.0.0");
}
