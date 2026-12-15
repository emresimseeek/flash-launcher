//! Store package verification, atomic unpacking, icon caching, and code deletion.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use flash_plugin_check::{Tier, check};
use flash_types::bundle::{BundleCaps, BundleKind, decode};
use flash_types::store::IndexVersion;
use ring::rand::{SecureRandom, SystemRandom};

use crate::plugins::external::hash::FolderHasher;
use crate::store::fetch::{is_valid_sha256_hex, sha256_hex};
use crate::store::rights::PluginRights;
use crate::store::state::icons_dir;

/// Maximum size of a store plugin icon PNG (1 MiB).
pub const STORE_ICON_BYTES: usize = 1024 * 1024;
/// PNG magic header bytes.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// Result of verifying and unpacking a store package bundle into a staging folder.
#[derive(Debug, Clone)]
pub struct StagedPackage {
    /// Staging folder under `<data>/plugins/store/.staging/<hex>/`.
    pub staging_dir: PathBuf,
    /// Folder blake3 pin (`blake3:<64 hex>`).
    pub pin: String,
    /// Optional PNG icon bytes extracted from the package.
    pub icon_png: Option<Vec<u8>>,
    /// Declared `renames.settings` map (`old_key -> Option<new_key>`) if present in `plugin.json`.
    pub setting_renames: Vec<(String, Option<String>)>,
    /// Every permission the staged manifest declares.
    pub rights: PluginRights,
}

/// Returns the package folder `<data>/plugins/store/<id with / as _>/`.
#[must_use]
pub fn store_package_dir(data_dir: &Path, plugin_id: &str) -> PathBuf {
    let slug = plugin_id.replace('/', "_");
    data_dir.join("plugins").join("store").join(slug)
}

/// Returns the staging parent folder `<data>/plugins/store/.staging/`.
#[must_use]
pub fn store_staging_root(data_dir: &Path) -> PathBuf {
    data_dir.join("plugins").join("store").join(".staging")
}

/// Unpacks a verified package bundle into a fresh staging folder, runs `flash-plugin-check` at
/// `Tier::Box`, and verifies that `plugin.json`'s `id`, `version`, `permissions.network` and, when the
/// entry signs them, every other permission match the signed index entry.
pub fn verify_and_stage_package(
    data_dir: &Path,
    plugin_id: &str,
    version: &IndexVersion,
    bundle_bytes: &[u8],
) -> Result<StagedPackage, &'static str> {
    let decoded = decode(bundle_bytes, BundleCaps::DEFAULT)
        .map_err(|_| "The package doesn't match its listing.")?;
    if decoded.kind != BundleKind::Package || decoded.files.len() != 3 {
        return Err("The package doesn't match its listing.");
    }

    let manifest_entry = decoded
        .files
        .iter()
        .find(|f| f.path == "plugin.json")
        .ok_or("The package doesn't match its listing.")?;
    let wasm_entry = decoded
        .files
        .iter()
        .find(|f| f.path == "plugin.wasm")
        .ok_or("The package doesn't match its listing.")?;
    let icon_entry = decoded
        .files
        .iter()
        .find(|f| f.path != "plugin.json" && f.path != "plugin.wasm")
        .ok_or("The package doesn't match its listing.")?;

    let staging_dir = create_staging_dir(data_dir)?;
    let write_res = (|| -> Result<(), &'static str> {
        write_staged_file(&staging_dir, manifest_entry.path, manifest_entry.bytes)?;
        write_staged_file(&staging_dir, wasm_entry.path, wasm_entry.bytes)?;
        write_staged_file(&staging_dir, icon_entry.path, icon_entry.bytes)?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let Ok(outcome) = check(&staging_dir, Tier::Box) else {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("The package doesn't match its listing.");
    };
    if outcome.error_count() > 0 {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("The package doesn't match its listing.");
    }
    let Some(manifest) = outcome.manifest else {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("The package doesn't match its listing.");
    };

    if manifest.id != plugin_id
        || manifest.version != version.version
        || manifest.icon.as_deref() != Some(icon_entry.path)
    {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("The package doesn't match its listing.");
    }

    let mut manifest_net = manifest
        .permissions
        .as_ref()
        .map_or_else(Vec::new, |p| p.network.clone());
    let mut index_net = version.network.clone();
    manifest_net.sort();
    index_net.sort();
    if manifest_net != index_net {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("The package doesn't match its listing.");
    }
    let rights = PluginRights::of_manifest(manifest.permissions.as_ref());
    if let Some(signed) = &version.permissions
        && rights.other != signed.clone().normalized()
    {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("The package doesn't match its listing.");
    }

    let setting_renames = parse_setting_renames(manifest_entry.bytes);
    let pin = FolderHasher::default().pin(&staging_dir).map_err(|_| {
        let _ = fs::remove_dir_all(&staging_dir);
        "The package doesn't match its listing."
    })?;
    let icon_png = if icon_entry.bytes.starts_with(&PNG_SIGNATURE)
        && icon_entry.bytes.len() <= STORE_ICON_BYTES
    {
        Some(icon_entry.bytes.to_vec())
    } else {
        None
    };

    Ok(StagedPackage {
        staging_dir,
        pin,
        icon_png,
        setting_renames,
        rights,
    })
}

/// Tracks an in-progress package swap so the previous folder is restored if config persistence fails.
pub struct PackageSwap {
    target_dir: PathBuf,
    backup_dir: PathBuf,
    had_old: bool,
}

impl PackageSwap {
    /// Removes the `.old` backup after config persistence succeeds.
    pub fn finalize(self) {
        if self.had_old {
            let _ = fs::remove_dir_all(&self.backup_dir);
        }
    }

    /// Restores the `.old` backup (or removes the newly placed folder) if config persistence fails.
    pub fn rollback(self) {
        let _ = fs::remove_dir_all(&self.target_dir);
        if self.had_old {
            let _ = fs::rename(&self.backup_dir, &self.target_dir);
        }
    }
}

/// Atomically swaps `staging_dir` into `target_dir`, keeping any previous folder at `.old` until
/// the caller invokes [`PackageSwap::finalize`] or [`PackageSwap::rollback`].
pub fn commit_staged_package(
    staging_dir: &Path,
    target_dir: &Path,
) -> Result<PackageSwap, &'static str> {
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent).map_err(|_| "Couldn't create plugin folder.")?;
    }
    let backup_dir = target_dir.with_extension("old");
    let had_old = target_dir.exists();
    if had_old {
        let _ = fs::remove_dir_all(&backup_dir);
        fs::rename(target_dir, &backup_dir).map_err(|_| "Couldn't replace plugin folder.")?;
    }
    if fs::rename(staging_dir, target_dir).is_err() {
        if had_old {
            let _ = fs::rename(&backup_dir, target_dir);
        }
        return Err("Couldn't install plugin folder.");
    }
    Ok(PackageSwap {
        target_dir: target_dir.to_path_buf(),
        backup_dir,
        had_old,
    })
}

/// Deletes a store plugin's code folder (`plugins/store/<slug>/`) and compiled box cache
/// (`plugins/box/<slug>/`), keeping user data and state folders intact.
pub fn delete_store_plugin_code(data_dir: &Path, plugin_id: &str) {
    let slug = plugin_id.replace('/', "_");
    let _ = fs::remove_dir_all(data_dir.join("plugins").join("store").join(&slug));
    let _ = fs::remove_dir_all(data_dir.join("plugins").join("box").join(&slug));
}

/// Deletes leftover staging directories under `<data>/plugins/store/.staging/`.
pub fn sweep_staging(data_dir: &Path) {
    let root = store_staging_root(data_dir);
    let _ = fs::remove_dir_all(root);
}

/// Saves a verified PNG icon into `<data>/store/icons/<sha256>.png` and returns its path.
#[must_use]
pub fn cache_icon_png(data_dir: &Path, png_bytes: &[u8]) -> Option<PathBuf> {
    if png_bytes.len() > STORE_ICON_BYTES || !png_bytes.starts_with(&PNG_SIGNATURE) {
        return None;
    }
    let sha = sha256_hex(png_bytes);
    let dir = icons_dir(data_dir);
    fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!("{sha}.png.tmp"));
    let target = dir.join(format!("{sha}.png"));
    fs::write(&tmp, png_bytes).ok()?;
    fs::rename(&tmp, &target).ok()?;
    Some(target)
}

/// Returns true when `path` is a regular file within `STORE_ICON_BYTES` carrying the PNG magic header.
#[must_use]
pub fn is_verified_png_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let len = meta.len();
    if len < PNG_SIGNATURE.len() as u64 || len > STORE_ICON_BYTES as u64 {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 8];
    file.read_exact(&mut header).is_ok() && header == PNG_SIGNATURE
}

/// Returns `<data>/store/icons/<sha256>.png` when `sha256` is valid and a verified PNG exists there.
#[must_use]
pub fn existing_cached_icon_path(data_dir: &Path, sha256: &str) -> Option<PathBuf> {
    if !is_valid_sha256_hex(sha256) {
        return None;
    }
    let path = icons_dir(data_dir).join(format!("{sha256}.png"));
    is_verified_png_file(&path).then_some(path)
}

/// Returns the verified PNG icon path inside an installed store plugin folder (`<data>/plugins/store/<slug>/`).
#[must_use]
pub fn installed_plugin_icon_path(data_dir: &Path, plugin_id: &str) -> Option<PathBuf> {
    let dir = store_package_dir(data_dir, plugin_id);
    let default_icon = dir.join("icon.png");
    if is_verified_png_file(&default_icon) {
        return Some(default_icon);
    }
    let manifest_bytes = fs::read(dir.join("plugin.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes).ok()?;
    let rel = manifest.get("icon").and_then(serde_json::Value::as_str)?;
    let rel_path = Path::new(rel);
    if !rel_path
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let candidate = dir.join(rel_path);
    (candidate.starts_with(&dir) && is_verified_png_file(&candidate)).then_some(candidate)
}

fn create_staging_dir(data_dir: &Path) -> Result<PathBuf, &'static str> {
    let root = store_staging_root(data_dir);
    fs::create_dir_all(&root).map_err(|_| "Couldn't create staging folder.")?;
    let mut rnd = [0u8; 8];
    let _ = SystemRandom::new().fill(&mut rnd);
    let hex = flash_types::store::encode_hex_lower(&rnd);
    let dir = root.join(hex);
    fs::create_dir_all(&dir).map_err(|_| "Couldn't create staging folder.")?;
    Ok(dir)
}

fn write_staged_file(staging_dir: &Path, rel: &str, bytes: &[u8]) -> Result<(), &'static str> {
    // The bundle codec already refuses such names; this keeps a write from ever landing outside
    // the staging folder should that rule and this platform's path parsing ever disagree.
    let rel_path = Path::new(rel);
    let is_plain_relative = rel_path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let dest = staging_dir.join(rel_path);
    if !is_plain_relative || !dest.starts_with(staging_dir) {
        return Err("The package doesn't match its listing.");
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|_| "Couldn't write package file.")?;
    }
    // The staging folder starts empty, so a name that is already there is a second entry the
    // file system folds onto an earlier one (`PLUGIN.JSON` onto `plugin.json` on NTFS and APFS):
    // overwriting it would install bytes other than the ones the bundle carries under that name.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dest)
        .map_err(|err| {
            if err.kind() == ErrorKind::AlreadyExists {
                "The package doesn't match its listing."
            } else {
                "Couldn't write package file."
            }
        })?;
    file.write_all(bytes)
        .map_err(|_| "Couldn't write package file.")
}

fn parse_setting_renames(manifest_bytes: &[u8]) -> Vec<(String, Option<String>)> {
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(manifest_bytes) else {
        return Vec::new();
    };
    let Some(map) = json
        .get("renames")
        .and_then(|r| r.get("settings"))
        .and_then(serde_json::Value::as_object)
    else {
        return Vec::new();
    };
    map.iter()
        .map(|(old_key, val)| (old_key.clone(), val.as_str().map(str::to_owned)))
        .collect()
}

#[cfg(test)]
mod staged_path_tests {
    use super::write_staged_file;

    #[test]
    fn staged_file_outside_the_staging_folder_is_refused() {
        let scratch = flash_testkit::Scratch::new("core", "store_staged_escape");
        let staging = scratch.path().join("store").join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let absolute = scratch.path().join("absolute.txt");
        let parent_hop = if cfg!(windows) {
            r"..\hop.txt"
        } else {
            "../hop.txt"
        };
        for rel in [parent_hop, absolute.to_str().unwrap(), "./dot.txt"] {
            assert_eq!(
                write_staged_file(&staging, rel, b"x"),
                Err("The package doesn't match its listing."),
                "{rel}"
            );
        }
        assert!(!scratch.path().join("store").join("hop.txt").exists());
        assert!(!absolute.exists());
        assert!(!staging.join("dot.txt").exists());
    }

    #[test]
    fn staged_file_never_replaces_an_entry_already_written() {
        let scratch = flash_testkit::Scratch::new("core", "store_staged_twice");
        let staging = scratch.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        write_staged_file(&staging, "plugin.json", b"first").unwrap();
        assert_eq!(
            write_staged_file(&staging, "plugin.json", b"second"),
            Err("The package doesn't match its listing.")
        );
        assert_eq!(
            std::fs::read(staging.join("plugin.json")).unwrap(),
            b"first"
        );
    }

    #[test]
    fn staged_file_differing_only_in_case_never_replaces_the_manifest() {
        let scratch = flash_testkit::Scratch::new("core", "store_staged_case");
        let staging = scratch.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        write_staged_file(&staging, "plugin.json", b"manifest").unwrap();
        // A case-sensitive folder keeps both files; a folding one must refuse the second name.
        let _ = write_staged_file(&staging, "PLUGIN.JSON", b"other");
        assert_eq!(
            std::fs::read(staging.join("plugin.json")).unwrap(),
            b"manifest"
        );
    }

    #[test]
    fn staged_file_in_a_nested_folder_is_written() {
        let scratch = flash_testkit::Scratch::new("core", "store_staged_nested");
        let staging = scratch.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        write_staged_file(&staging, "assets/icons/icon.png", b"png").unwrap();
        assert_eq!(
            std::fs::read(staging.join("assets").join("icons").join("icon.png")).unwrap(),
            b"png"
        );
    }
}
