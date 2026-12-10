//! Single-file ESM bundler (`flash build --local` and `flash dev`) for Node plugins.
//!
//! Keeps `node_modules/` completely out of Flash's hashed/pinned folder by producing a clean
//! self-contained output folder (`dist/` by default) with `main.mjs`, rewritten `plugin.json`,
//! icons, and `help.md`.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_plugin_check::{Tier, check};
use flash_plugin_host::{SpawnSpec, run_once};
use serde_json::Value;

const BUNDLE_RUN_MS: u64 = 60_000;
const BUNDLE_OUTPUT_BYTES: usize = 1024 * 1024;

/// Whether `<folder>/package.json` declares non-empty runtime `dependencies`.
pub(crate) fn has_npm_dependencies(folder: &Path) -> bool {
    let pkg = folder.join("package.json");
    let Ok(bytes) = fs::read(pkg) else {
        return false;
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    val.get("dependencies")
        .and_then(Value::as_object)
        .is_some_and(|map| !map.is_empty())
}

/// Searches `<folder>/node_modules/.bin/esbuild` and ancestor `node_modules/.bin/esbuild`.
pub(crate) fn find_esbuild(folder: &Path) -> Option<PathBuf> {
    let raw = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let start = raw
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map_or(raw.clone(), PathBuf::from);
    let bin_name = if cfg!(windows) {
        "esbuild.cmd"
    } else {
        "esbuild"
    };
    let mut cur: Option<&Path> = Some(start.as_path());
    while let Some(dir) = cur {
        let candidate = dir.join("node_modules").join(".bin").join(bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
        cur = dir.parent();
    }
    None
}

/// Builds a clean local Node plugin package into `out_dir` (default `<folder>/dist`).
///
/// If `esbuild` is available, bundles `main` and all local/npm imports into a single `main.mjs`.
/// If there are no npm `dependencies` and `esbuild` is absent, copies the plugin's clean source
/// files (excluding `node_modules/`, `dist/`, `.git/`, and `test/`).
pub(crate) fn run_local_bundle(
    folder: &Path,
    explicit_out: Option<&Path>,
) -> Result<PathBuf, String> {
    let manifest_path = folder.join("plugin.json");
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|err| format!("cannot read {}: {err}", manifest_path.display()))?;
    let mut manifest: Value =
        serde_json::from_str(&raw).map_err(|err| format!("invalid plugin.json: {err}"))?;
    let main_rel = manifest
        .get("main")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| "plugin.json must specify `main` for --local builds".to_owned())?;

    let out_dir = explicit_out.map_or_else(|| folder.join("dist"), Path::to_path_buf);
    if out_dir.exists() {
        fs::remove_dir_all(&out_dir)
            .map_err(|err| format!("cannot clean {}: {err}", out_dir.display()))?;
    }
    fs::create_dir_all(&out_dir)
        .map_err(|err| format!("cannot create {}: {err}", out_dir.display()))?;

    let needs_npm = has_npm_dependencies(folder);
    if let Some(esbuild) = find_esbuild(folder) {
        bundle_with_esbuild(folder, &esbuild, &main_rel, &out_dir)?;
        if let Some(obj) = manifest.as_object_mut() {
            obj.insert("main".to_owned(), Value::String("main.mjs".to_owned()));
        }
        copy_manifest_assets(folder, &out_dir, &manifest)?;
        let pretty = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        fs::write(out_dir.join("plugin.json"), format!("{pretty}\n"))
            .map_err(|err| format!("cannot write plugin.json: {err}"))?;
        fs::write(
            out_dir.join("package.json"),
            "{\n  \"type\": \"module\"\n}\n",
        )
        .map_err(|err| format!("cannot write package.json: {err}"))?;
    } else if needs_npm {
        return Err(
            "package.json declares npm dependencies, which require esbuild to bundle; run `npm i -D esbuild`"
                .to_owned(),
        );
    } else {
        copy_clean_source_tree(folder, &out_dir)?;
    }

    let checked = check(&out_dir, Tier::Install)
        .map_err(|err| format!("failed to validate output folder: {err}"))?;
    if checked.error_count() > 0 {
        let first = checked
            .first_error_message()
            .unwrap_or("output failed plugin check");
        return Err(format!("bundled output failed check: {first}"));
    }

    Ok(out_dir)
}

fn bundle_with_esbuild(
    folder: &Path,
    esbuild: &Path,
    main_rel: &str,
    out_dir: &Path,
) -> Result<(), String> {
    let entry = folder.join(main_rel);
    let outfile = out_dir.join("main.mjs");
    let spec = SpawnSpec {
        program: esbuild.to_path_buf(),
        args: vec![
            entry.into_os_string(),
            OsString::from("--bundle"),
            OsString::from("--format=esm"),
            OsString::from("--platform=node"),
            OsString::from("--target=node24"),
            OsString::from("--packages=bundle"),
            OsString::from(format!("--outfile={}", outfile.display())),
        ],
        cwd: folder.to_path_buf(),
    };
    let res = run_once(
        &spec,
        Duration::from_millis(BUNDLE_RUN_MS),
        BUNDLE_OUTPUT_BYTES,
    )
    .map_err(|err| format!("failed to run esbuild: {err}"))?;
    if res.is_timed_out || res.exit_code != Some(0) {
        return Err(format!("esbuild failed: {}", res.output.trim()));
    }
    Ok(())
}

fn copy_manifest_assets(src: &Path, dst: &Path, manifest: &Value) -> Result<(), String> {
    if let Some(icon) = manifest.get("icon").and_then(Value::as_str) {
        copy_optional(src, dst, icon)?;
    }
    if let Some(menu_icon) = manifest
        .get("menuBar")
        .and_then(Value::as_object)
        .and_then(|mb| mb.get("icon"))
        .and_then(Value::as_str)
    {
        copy_optional(src, dst, menu_icon)?;
    }
    copy_optional(src, dst, "help.md")?;
    Ok(())
}

fn copy_optional(src: &Path, dst: &Path, rel: &str) -> Result<(), String> {
    let from = src.join(rel);
    if !from.is_file() {
        return Ok(());
    }
    let to = dst.join(rel);
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create parent dir: {e}"))?;
    }
    fs::copy(&from, &to).map_err(|e| format!("cannot copy {rel}: {e}"))?;
    Ok(())
}

fn copy_clean_source_tree(src: &Path, dst: &Path) -> Result<(), String> {
    let canonical_dst = fs::canonicalize(dst).unwrap_or_else(|_| dst.to_path_buf());
    copy_clean_recursive(src, src, dst, &canonical_dst)
}

fn copy_clean_recursive(
    root: &Path,
    dir: &Path,
    dst_root: &Path,
    canonical_dst: &Path,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read_dir entry failed: {e}"))?;
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            ".git" | "node_modules" | "dist" | "test" | ".DS_Store"
        ) {
            continue;
        }
        if fs::canonicalize(&path).is_ok_and(|c| c == canonical_dst) {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|e| format!("path prefix error: {e}"))?;
        let target = dst_root.join(rel);
        let meta =
            fs::symlink_metadata(&path).map_err(|e| format!("stat {}: {e}", path.display()))?;
        if meta.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("mkdir {}: {e}", target.display()))?;
            copy_clean_recursive(root, &path, dst_root, canonical_dst)?;
        } else if meta.is_file() {
            fs::copy(&path, &target).map_err(|e| format!("copy {}: {e}", rel.display()))?;
        }
    }
    Ok(())
}
