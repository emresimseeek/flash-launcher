//! SDK-copy checks (`sdk/stale`, `sdk/imports`) and TypeScript checks (`ts/missing`, `ts/version`,
//! `parse_tsc_output`). This module never spawns a child process.

use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_protocol::manifest::{Manifest, Runtime};
use serde_json::Value;

use crate::rules::Finding;

/// Exact TypeScript version Flash pins and checks against `sdk/package.json`.
pub const TYPESCRIPT_VERSION: &str = "7.0.2";

/// Minimum TypeScript `(major, minor)` version supporting `--erasableSyntaxOnly` and
/// `--verbatimModuleSyntax`.
pub const MIN_TYPESCRIPT_VERSION: (u32, u32) = (5, 8);

/// Human-readable minimum TypeScript version.
pub const MIN_TYPESCRIPT_VERSION_STR: &str = "5.8";

/// Whether `version` parses as a semantic version `>= MIN_TYPESCRIPT_VERSION` (5.8+).
#[must_use]
pub fn is_supported_typescript_version(version: &str) -> bool {
    let core = version.trim().split(['-', '+']).next().unwrap_or_default();
    let mut parts = core.split('.');
    let Some(major) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
        return false;
    };
    let Some(minor) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
        return false;
    };
    (major, minor) >= MIN_TYPESCRIPT_VERSION
}

/// Whether `manifest` is a Node plugin.
#[must_use]
pub fn is_node_plugin(manifest: &Manifest) -> bool {
    manifest.runtime == Some(Runtime::Node) && manifest.main.is_some()
}

/// Whether `manifest` has a `.ts` or `.mts` main that needs TypeScript type checking.
#[must_use]
pub fn needs_tsc(manifest: &Manifest) -> bool {
    if !is_node_plugin(manifest) {
        return false;
    }
    manifest.main.as_deref().is_some_and(|main| {
        Path::new(main)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ts") || ext.eq_ignore_ascii_case("mts"))
    })
}

/// Whether `sdk/*` rules should run on `folder` for `manifest`.
///
/// Node plugins with a `.ts`/`.mts` main always get `sdk/*` rules; an `.mjs` main gets them only
/// when `flash/` exists. Exec plugins never get them.
#[must_use]
pub fn should_check_sdk(folder: &Path, manifest: &Manifest) -> bool {
    if !is_node_plugin(manifest) {
        return false;
    }
    needs_tsc(manifest) || folder.join("flash").is_dir()
}

/// Checks `<folder>/flash/` against the expected `(file_name, content)` SDK set.
#[must_use]
pub fn check_sdk_copy(folder: &Path, expected: &[(&str, &str)]) -> Vec<Finding> {
    let mut out = Vec::new();
    let flash_dir = folder.join("flash");
    for (name, want) in expected {
        if *name == "env.d.ts" {
            continue;
        }
        let path = flash_dir.join(name);
        let rel = format!("flash/{name}");
        match fs::read(&path) {
            Ok(bytes) if bytes == want.as_bytes() => {}
            Ok(_) => out.push(Finding::warning(
                "sdk/stale",
                rel,
                0,
                0,
                "differs from this Flash's SDK copy; run `flash sdk`",
            )),
            Err(_) => out.push(Finding::warning(
                "sdk/stale",
                rel,
                0,
                0,
                "missing from flash/; run `flash sdk`",
            )),
        }
    }
    out
}

/// Checks `<folder>/package.json` for `"imports"` entries `"#flash"` and `"#flash/*"`.
#[must_use]
pub fn check_package_imports(folder: &Path) -> Vec<Finding> {
    let pkg_path = folder.join("package.json");
    let Ok(bytes) = fs::read(&pkg_path) else {
        return vec![Finding::warning(
            "sdk/imports",
            "package.json",
            0,
            0,
            "package.json lacks \"#flash\" or \"#flash/*\" imports",
        )];
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return vec![Finding::warning(
            "sdk/imports",
            "package.json",
            0,
            0,
            "package.json lacks \"#flash\" or \"#flash/*\" imports",
        )];
    };
    let imports = val.get("imports").and_then(Value::as_object);
    let has_both =
        imports.is_some_and(|map| map.contains_key("#flash") && map.contains_key("#flash/*"));
    if has_both {
        Vec::new()
    } else {
        vec![Finding::warning(
            "sdk/imports",
            "package.json",
            0,
            0,
            "package.json lacks \"#flash\" or \"#flash/*\" imports",
        )]
    }
}

/// Result of locating the `typescript` package from a plugin folder upward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeScriptFound {
    /// Found a supported `typescript` (`>= 5.8`); holds `<pkg>/bin/tsc`.
    Ok(PathBuf),
    /// No `typescript` package found in `node_modules` of `folder` or any ancestor.
    Missing,
    /// Found `typescript`, but its version is older than [`MIN_TYPESCRIPT_VERSION_STR`] or invalid.
    WrongVersion(String),
}

/// Searches `<folder>/node_modules/typescript` and each parent directory's `node_modules`.
#[must_use]
pub fn find_typescript(folder: &Path) -> TypeScriptFound {
    let raw = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    // Strip Windows verbatim `\\?\` prefix so Node.js `fs.realpathSync` does not fail with EISDIR on `C:`.
    let start = raw
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map_or(raw.clone(), PathBuf::from);
    let mut cur: Option<&Path> = Some(start.as_path());
    while let Some(dir) = cur {
        let pkg_dir = dir.join("node_modules").join("typescript");
        let pkg_json = pkg_dir.join("package.json");
        if pkg_json.is_file() {
            let version = fs::read(&pkg_json)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_default();
            if is_supported_typescript_version(&version) {
                return TypeScriptFound::Ok(pkg_dir.join("bin").join("tsc"));
            }
            return TypeScriptFound::WrongVersion(version);
        }
        cur = dir.parent();
    }
    TypeScriptFound::Missing
}

/// Parses `--pretty false` output from `tsc` into `ts/TS<code>` findings.
#[must_use]
pub fn parse_tsc_output(output: &str, exit_code: Option<i32>) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    for raw in output.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(parsed) = parse_tsc_diagnostic_line(line) {
            findings.push(parsed);
        } else if !line.is_empty()
            && (line.starts_with("  ") || line.starts_with('\t'))
            && let Some(last) = findings.last_mut()
        {
            last.message.push(' ');
            last.message.push_str(line.trim());
        }
    }
    if findings.is_empty() && exit_code != Some(0) {
        let first = output
            .lines()
            .map(|l| l.trim_end_matches('\r').trim())
            .find(|l| !l.is_empty())
            .unwrap_or("tsc failed");
        findings.push(Finding::error("ts/TS0", "", 0, 0, first));
    }
    findings
}

fn parse_tsc_diagnostic_line(line: &str) -> Option<Finding> {
    // Shape: `file(line,col): error TSnnnn: message` or `error TSnnnn: message`
    if let Some(rest) = line.strip_prefix("error TS") {
        let (code, msg) = rest.split_once(": ")?;
        if !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()) {
            return Some(Finding::error(format!("ts/TS{code}"), "", 0, 0, msg.trim()));
        }
        return None;
    }
    let marker = "): error TS";
    let marker_pos = line.find(marker)?;
    let before = &line[..marker_pos];
    let open_paren = before.rfind('(')?;
    let file_part = &before[..open_paren];
    let coords = &before[open_paren + 1..];
    let (line_str, col_str) = coords.split_once(',')?;
    let line_no: usize = line_str.parse().ok()?;
    let col_no: usize = col_str.parse().ok()?;
    let after = &line[marker_pos + marker.len()..];
    let (code, msg) = after.split_once(": ")?;
    if code.is_empty() || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let normalized_path = file_part.replace('\\', "/");
    Some(Finding::error(
        format!("ts/TS{code}"),
        normalized_path,
        line_no,
        col_no,
        msg.trim(),
    ))
}
