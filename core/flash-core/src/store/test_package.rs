//! Store package and listing fixtures shared by the store tests.

use flash_plugin_check::WASM_COMPONENT_MAGIC;
use flash_types::bundle::{BundleKind, encode};
use flash_types::store::{BlobRef, IndexPermissions, IndexVersion, IndexVersionParts};

use crate::store::fetch::sha256_hex;

/// The plugin id every fixture package carries.
pub(crate) const PLUGIN_ID: &str = "alice/demo";

const ICON_PNG: [u8; 12] = [
    0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 0, 0, 0, 0,
];

/// A box package bundle for `version` whose manifest declares `permissions` (a JSON object).
pub(crate) fn package_bundle(version: &str, permissions: &str) -> Vec<u8> {
    let manifest = format!(
        r#"{{"id":"{PLUGIN_ID}","name":"Demo","version":"{version}","api":"1.0","icon":"icon.png","permissions":{permissions}}}"#
    );
    encode(
        BundleKind::Package,
        &[
            ("plugin.json", manifest.as_bytes()),
            ("plugin.wasm", &WASM_COMPONENT_MAGIC),
            ("icon.png", &ICON_PNG),
        ],
    )
    .unwrap()
}

/// The signed index entry listing `bundle` as `version` with `network` and `permissions`.
pub(crate) fn listed_version(
    version: &str,
    bundle: &[u8],
    network: &[&str],
    permissions: Option<IndexPermissions>,
) -> IndexVersion {
    IndexVersion::new(IndexVersionParts {
        version: version.to_owned(),
        build: 1,
        api: "1.0".to_owned(),
        package: BlobRef::new(sha256_hex(bundle), bundle.len() as u64),
        source: BlobRef::new("b".repeat(64), 64),
        listing: BlobRef::new("c".repeat(64), 32),
        network: network.iter().map(|h| (*h).to_owned()).collect(),
        permissions,
        rollout_percent: 100,
        listed_at: 1_700_000_100,
    })
}
