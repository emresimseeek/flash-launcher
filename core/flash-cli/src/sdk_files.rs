//! The six SDK files embedded from `sdk/types/` for `flash sdk` and `flash check`, delegated to
//! `flash-plugin-scaffold` so Create Plugin and `flash sdk` share one copy.

use std::io;
use std::path::Path;

pub use flash_plugin_scaffold::SDK_FILES;

/// Writes all six SDK files plus `env.d.ts` into `<folder>/flash/`, creating the directory if
/// needed and leaving any other files untouched.
pub fn write_sdk(folder: &Path) -> io::Result<()> {
    let env_dts = flash_plugin_check::read_manifest(folder)
        .ok()
        .map(|manifest| flash_plugin_check::generate_env_dts(&manifest));
    flash_plugin_scaffold::write_sdk_files(folder, env_dts.as_deref())
}
