//! The shared rule set for local plugins and script folders.
//!
//! Install, the plugin loader, the prep thread, and the `flash` CLI all run these checks. This
//! crate performs only local file reads: no child processes, no threads, no network, and no access
//! to Flash's config or data folders.
#![forbid(unsafe_code)]

pub mod box_check;
pub mod env_dts;
pub mod json_pos;
pub mod manifest;
pub mod oauth_check;
pub mod rules;
pub mod script;
pub mod script_args;
pub mod sdk_ts;
pub mod walk;

#[cfg(test)]
mod tests;

use std::path::Path;

use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::message::Os;

pub use box_check::{
    JCO_FLAGS, JCO_VERSION, JcoFound, WASM_COMPONENT_MAGIC, check_box_permissions, check_box_wasm,
    find_jco,
};
pub use env_dts::{check_env_dts, generate_env_dts};
pub use manifest::{
    ManifestProblem, check_box_manifest, check_box_manifest_for_os, check_manifest,
    check_manifest_for_os, read_box_manifest, read_manifest,
};
pub use rules::{Finding, RULES, RuleDef, RuleScope, Severity};
pub use script::{
    BrokenScript, MAX_SCRIPTS, ParsedHeader, Runnability, SCRIPT_ARGUMENT_BYTES,
    SCRIPT_DESCRIPTION_BYTES, SCRIPT_DISPLAY_NAME_BYTES, SCRIPT_HEADER_BYTES, SCRIPT_KEYS,
    SCRIPT_NAME_BYTES, SCRIPT_SLUG_BYTES, SCRIPT_TITLE_BYTES, ScriptCommand, ScriptFolderReport,
    ScriptHeader, ScriptKeyDef, ScriptMode, check_runnability, check_script_folder,
    is_valid_script_name, parse_script_header, read_script_header, script_display_name,
    script_folder_id, script_folder_slug,
};
pub use script_args::{
    DEFAULT_INLINE_REFRESH_SECS, MAX_REFRESH_SECS, MAX_SCRIPT_ARGUMENTS, MIN_REFRESH_SECS,
    ScriptArgType, ScriptArgument, parse_argument_spec, parse_refresh_time, split_script_args,
};
pub use sdk_ts::{
    MIN_TYPESCRIPT_VERSION, MIN_TYPESCRIPT_VERSION_STR, TYPESCRIPT_VERSION, TypeScriptFound,
    check_package_imports, check_sdk_copy, find_typescript, is_node_plugin,
    is_supported_typescript_version, needs_tsc, parse_tsc_output, should_check_sdk,
};
pub use walk::{Listed, MAX_BYTES, MAX_FILES, WalkCaps, WalkError, walk, walk_with_caps};

/// Which rules [`check`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Install-blocking rules only (no warnings, no SDK-copy or TypeScript checks).
    Install,
    /// Full author checks (includes warnings; SDK and TypeScript rules are added by the caller).
    Author,
    /// Box package rules (no `runtime`/`main`/`exec`, valid `plugin.wasm`, strict host/files
    /// permissions).
    Box,
}

/// What kind of folder [`check`] detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKind {
    /// Contains `plugin.json`.
    Plugin,
    /// No `plugin.json`; contains script commands.
    Scripts,
    /// Neither `plugin.json` nor any script command.
    Empty,
}

impl FolderKind {
    /// Lowercase word used in the CLI summary line.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            FolderKind::Plugin => "plugin",
            FolderKind::Scripts => "scripts",
            FolderKind::Empty => "folder",
        }
    }
}

/// Result of checking a folder.
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    /// Detected kind.
    pub kind: FolderKind,
    /// Plugin id (`author/name`) or script folder id (`scripts/<slug>`), when known.
    pub id: String,
    /// Parsed manifest, when `kind == FolderKind::Plugin` and JSON parsed.
    pub manifest: Option<Manifest>,
    /// Script folder report, when `kind == FolderKind::Scripts`.
    pub scripts: Option<ScriptFolderReport>,
    /// Canonical walk listing, when the folder walk succeeded.
    pub listing: Option<Vec<Listed>>,
    /// Sorted findings.
    pub findings: Vec<Finding>,
}

impl CheckOutcome {
    /// Number of error findings.
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == Severity::Error)
            .count()
    }

    /// Number of warning findings.
    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == Severity::Warning)
            .count()
    }

    /// First error message, if any (never includes an absolute path).
    #[must_use]
    pub fn first_error_message(&self) -> Option<&str> {
        self.findings
            .iter()
            .find(|f| f.severity == Severity::Error)
            .map(|f| f.message.as_str())
    }

    /// Formats the canonical summary line (`ok: ...` or `failed: ...`).
    #[must_use]
    pub fn summary_line(&self) -> String {
        let errors = self.error_count();
        let warnings = self.warning_count();
        let status = if errors == 0 { "ok" } else { "failed" };
        let err_word = if errors == 1 { "error" } else { "errors" };
        let warn_word = if warnings == 1 { "warning" } else { "warnings" };
        if self.id.is_empty() {
            format!(
                "{status}: {}, {errors} {err_word}, {warnings} {warn_word}",
                self.kind.as_str()
            )
        } else {
            format!(
                "{status}: {} {}, {errors} {err_word}, {warnings} {warn_word}",
                self.kind.as_str(),
                self.id
            )
        }
    }
}

/// Checks `folder` at `tier` using the production walk caps.
pub fn check(folder: &Path, tier: Tier) -> std::io::Result<CheckOutcome> {
    let target_os = if tier == Tier::Author {
        None
    } else {
        Some(Os::current())
    };
    check_with_caps_for_os(folder, tier, WalkCaps::default(), target_os)
}

/// Checks `folder` at `tier` judging `platforms` against `target_os` when given.
pub fn check_for_os(
    folder: &Path,
    tier: Tier,
    target_os: Option<Os>,
) -> std::io::Result<CheckOutcome> {
    check_with_caps_for_os(folder, tier, WalkCaps::default(), target_os)
}

/// Checks `folder` at `tier` with explicit walk caps.
pub fn check_with_caps(folder: &Path, tier: Tier, caps: WalkCaps) -> std::io::Result<CheckOutcome> {
    let target_os = if tier == Tier::Author {
        None
    } else {
        Some(Os::current())
    };
    check_with_caps_for_os(folder, tier, caps, target_os)
}

/// Checks `folder` at `tier` with explicit walk caps and optional target OS.
pub fn check_with_caps_for_os(
    folder: &Path,
    tier: Tier,
    caps: WalkCaps,
    target_os: Option<Os>,
) -> std::io::Result<CheckOutcome> {
    if !folder.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "folder does not exist or is not a directory",
        ));
    }

    let include_warnings = tier == Tier::Author;
    let mut findings = Vec::new();
    let listing = match walk_with_caps(folder, caps) {
        Ok(list) => Some(list),
        Err(err) => {
            findings.push(err.into_finding());
            None
        }
    };

    if tier == Tier::Box {
        let (manifest, manifest_findings) =
            check_box_manifest_for_os(folder, include_warnings, target_os);
        findings.extend(manifest_findings);
        findings.extend(check_box_wasm(folder));
        Finding::sort(&mut findings);
        let id = manifest.as_ref().map_or_default(|m| m.id.clone());
        return Ok(CheckOutcome {
            kind: FolderKind::Plugin,
            id,
            manifest,
            scripts: None,
            listing,
            findings,
        });
    }

    if folder.join("plugin.json").exists() {
        let (manifest, manifest_findings) =
            check_manifest_for_os(folder, include_warnings, target_os);
        if include_warnings && let Some(m) = &manifest {
            findings.extend(check_box_permissions(m, false));
        }
        findings.extend(manifest_findings);
        Finding::sort(&mut findings);
        let id = manifest.as_ref().map_or_default(|m| m.id.clone());
        return Ok(CheckOutcome {
            kind: FolderKind::Plugin,
            id,
            manifest,
            scripts: None,
            listing,
            findings,
        });
    }

    let script_report = check_script_folder(folder, include_warnings)?;
    if script_report.candidate_count == 0 {
        findings.push(Finding::error(
            "folder/empty",
            "",
            0,
            0,
            "neither plugin.json nor a script command is found",
        ));
        Finding::sort(&mut findings);
        return Ok(CheckOutcome {
            kind: FolderKind::Empty,
            id: String::new(),
            manifest: None,
            scripts: None,
            listing,
            findings,
        });
    }

    findings.extend(script_report.findings.iter().cloned());
    Finding::sort(&mut findings);
    Ok(CheckOutcome {
        kind: FolderKind::Scripts,
        id: script_folder_id(folder),
        manifest: None,
        scripts: Some(script_report),
        listing,
        findings,
    })
}
