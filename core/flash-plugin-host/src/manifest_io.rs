//! Reading a `plugin.json` from disk through `flash-plugin-check`.

use std::path::Path;

use flash_plugin_protocol::manifest::Manifest;

pub use flash_plugin_check::{ManifestProblem, read_manifest};

use crate::api::ManifestRead;

/// The production [`ManifestRead`]: delegates to [`read_manifest`].
#[derive(Debug, Default, Clone, Copy)]
pub struct FsManifests;

impl ManifestRead for FsManifests {
    fn read(&self, folder: &Path) -> Result<Manifest, String> {
        read_manifest(folder).map_err(|problem| match problem {
            ManifestProblem::Missing => "plugin.json is missing".to_owned(),
            ManifestProblem::Invalid(why) => why,
            ManifestProblem::NeedsNewerFlash(api) => format!("api {api} needs a newer Flash"),
        })
    }
}
