//! Box package rules (`box/entry`, `box/wasm`, `box/host`, `box/files`) and jco discovery for
//! `flash build`.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use flash_plugin_protocol::limits::{BOX_WASM_BYTES, NET_MAX_HOSTS};
use flash_plugin_protocol::manifest::{Manifest, is_valid_declared_host};

use crate::rules::{Finding, Severity};

/// Pinned `@bytecodealliance/jco` version required by `flash build`.
pub const JCO_VERSION: &str = "1.42.0";

/// Flags passed to `jco` when building a box component with the async `QuickJS` runtime.
pub const JCO_FLAGS: &[&str] = &["componentize", "--backend", "qjs"];

/// 8-byte WebAssembly component model binary header.
pub const WASM_COMPONENT_MAGIC: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];

/// Result of searching upwards from a plugin folder for `@bytecodealliance/jco`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JcoFound {
    /// Found `jco` CLI script at the exact pinned [`JCO_VERSION`].
    Found {
        /// Path to `node_modules/@bytecodealliance/jco/src/jco.js` (or `bin`).
        cli_path: PathBuf,
        /// Version string read from `package.json`.
        version: String,
    },
    /// Found `jco` at a version other than [`JCO_VERSION`].
    WrongVersion {
        /// Version string read from `package.json`.
        found: String,
    },
    /// No `@bytecodealliance/jco` package found in any ancestor `node_modules`.
    Missing,
}

/// Searches upwards from `folder` for `node_modules/@bytecodealliance/jco/package.json`.
#[must_use]
pub fn find_jco(folder: &Path) -> JcoFound {
    for ancestor in folder.ancestors() {
        let pkg_dir = ancestor.join("node_modules/@bytecodealliance/jco");
        let pkg_json = pkg_dir.join("package.json");
        let Ok(text) = fs::read_to_string(&pkg_json) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(version) = val.get("version").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if version != JCO_VERSION {
            return JcoFound::WrongVersion {
                found: version.to_owned(),
            };
        }
        let bin_rel = val
            .get("bin")
            .and_then(|b| {
                b.as_str()
                    .or_else(|| b.get("jco").and_then(serde_json::Value::as_str))
            })
            .unwrap_or("src/jco.js");
        let cli_path = pkg_dir.join(bin_rel);
        if cli_path.is_file() {
            return JcoFound::Found {
                cli_path,
                version: version.to_owned(),
            };
        }
    }
    JcoFound::Missing
}

/// Checks `<folder>/plugin.wasm` against `box/wasm`: present, regular file, not a symlink or
/// reparse point, at most 16 MiB, and starting with the 8-byte WebAssembly component header.
#[must_use]
pub fn check_box_wasm(folder: &Path) -> Vec<Finding> {
    let path = folder.join("plugin.wasm");
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return vec![Finding::error(
            "box/wasm",
            "plugin.wasm",
            0,
            0,
            "plugin.wasm is missing",
        )];
    };
    if is_link_or_reparse(&meta) {
        return vec![Finding::error(
            "box/wasm",
            "plugin.wasm",
            0,
            0,
            "plugin.wasm must not be a link",
        )];
    }
    if !meta.is_file() {
        return vec![Finding::error(
            "box/wasm",
            "plugin.wasm",
            0,
            0,
            "plugin.wasm must be a regular file",
        )];
    }
    if meta.len() > BOX_WASM_BYTES as u64 {
        return vec![Finding::error(
            "box/wasm",
            "plugin.wasm",
            0,
            0,
            "plugin.wasm exceeds 16 MiB",
        )];
    }
    let mut head = [0u8; 8];
    let ok = File::open(&path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && head == WASM_COMPONENT_MAGIC;
    if !ok {
        return vec![Finding::error(
            "box/wasm",
            "plugin.wasm",
            0,
            0,
            "plugin.wasm does not start with the WebAssembly component header",
        )];
    }
    Vec::new()
}

/// Checks `permissions.network` (`box/host`) and `permissions.files` (`box/files`).
///
/// Violations are errors for box packages and warnings for local plugins.
#[must_use]
pub fn check_box_permissions(manifest: &Manifest, is_box: bool) -> Vec<Finding> {
    let Some(perms) = &manifest.permissions else {
        return Vec::new();
    };
    let severity = if is_box {
        Severity::Error
    } else {
        Severity::Warning
    };
    let mut findings = Vec::new();
    if perms.network.len() > NET_MAX_HOSTS {
        findings.push(Finding {
            rule: "box/host".to_owned(),
            severity,
            path: "plugin.json".to_owned(),
            line: 0,
            col: 0,
            message: format!("permissions.network has more than {NET_MAX_HOSTS} hosts"),
        });
    }
    for host in &perms.network {
        if !is_valid_declared_host(host) {
            findings.push(Finding {
                rule: "box/host".to_owned(),
                severity,
                path: "plugin.json".to_owned(),
                line: 0,
                col: 0,
                message: "permissions.network entry breaks host syntax rules".to_owned(),
            });
            break;
        }
    }
    if !perms.files.is_empty() {
        findings.push(Finding {
            rule: "box/files".to_owned(),
            severity,
            path: "plugin.json".to_owned(),
            line: 0,
            col: 0,
            message: "permissions.files must be empty for a box package".to_owned(),
        });
    }
    findings
}

fn is_link_or_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
