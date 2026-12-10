//! JSON report formatting and deterministic source bundle helpers for store pipeline stages.

use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_check::{Finding as CheckFinding, Severity as CheckSeverity};
use flash_types::bundle::{BundleKind, encode as encode_bundle};
use flash_types::store::{
    BundleSummary, Finding as WireFinding, FindingParts, Report, Severity as WireSeverity,
    encode_hex_lower,
};
use ring::digest::{SHA256, digest};

/// Output mode for `flash check`, `flash build`, and `flash audit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
}

impl OutputFormat {
    /// Parses `"text"` or `"json"`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "text" => Some(Self::Text),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

/// Converts local check findings into the shared store wire representation.
#[must_use]
pub fn to_wire_findings(findings: &[CheckFinding]) -> Vec<WireFinding> {
    findings
        .iter()
        .map(|f| {
            let severity = match f.severity {
                CheckSeverity::Error => WireSeverity::Error,
                CheckSeverity::Warning => WireSeverity::Warning,
            };
            WireFinding::new(FindingParts {
                rule: f.rule.clone(),
                severity,
                path: f.path.clone(),
                line: u32::try_from(f.line).unwrap_or(u32::MAX),
                col: u32::try_from(f.col).unwrap_or(u32::MAX),
                message: f.message.clone(),
            })
        })
        .collect()
}

/// Builds a shared [`Report`] from check findings and an optional source bundle summary.
#[must_use]
pub fn build_report(findings: &[CheckFinding], bundle: Option<BundleSummary>) -> Report {
    let wire = to_wire_findings(findings);
    let errors = u32::try_from(
        findings
            .iter()
            .filter(|f| f.severity == CheckSeverity::Error)
            .count(),
    )
    .unwrap_or(u32::MAX);
    let warnings = u32::try_from(
        findings
            .iter()
            .filter(|f| f.severity == CheckSeverity::Warning)
            .count(),
    )
    .unwrap_or(u32::MAX);
    let report = Report::new(wire, errors, warnings);
    match bundle {
        Some(summary) => report.with_bundle(summary),
        None => report,
    }
}

/// Emits a [`Report`] JSON line to stdout and returns `0` (clean) or `1` (errors).
///
/// Never returns exit code `2`, which the store worker reserves for CLI usage errors.
pub fn emit_json_report(findings: &[CheckFinding], bundle: Option<BundleSummary>) -> i32 {
    let report = build_report(findings, bundle);
    match serde_json::to_string(&report) {
        Ok(line) => {
            println!("{line}");
            i32::from(report.errors > 0)
        }
        Err(err) => {
            eprintln!("flash: failed to serialize report: {err}");
            1
        }
    }
}

/// Emits a single-error [`Report`] JSON line to stdout and returns `1`.
pub fn emit_json_error(rule: &str, path: &str, message: impl Into<String>) -> i32 {
    let finding = CheckFinding::error(rule, path, 0, 0, message.into());
    emit_json_report(&[finding], None)
}

/// Encodes a plugin source folder into a deterministic `flash-bundle 1` source bundle and returns
/// its raw bytes alongside the [`BundleSummary`].
pub fn encode_source_bundle(folder: &Path) -> Result<(Vec<u8>, BundleSummary), String> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    collect_source_files(folder, folder, &mut entries)?;
    entries.sort_by(|(a, _), (b, _)| a.as_bytes().cmp(b.as_bytes()));
    let refs: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
        .collect();
    let encoded =
        encode_bundle(BundleKind::Source, &refs).map_err(|err| format!("bundle error: {err}"))?;
    let hash = digest(&SHA256, &encoded);
    let sha256_hex = encode_hex_lower(hash.as_ref());
    let file_count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    let total_bytes = u64::try_from(encoded.len()).unwrap_or(u64::MAX);
    let summary = BundleSummary::new(file_count, total_bytes, sha256_hex);
    Ok((encoded, summary))
}

fn collect_source_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let read_dir =
        fs::read_dir(dir).map_err(|err| format!("cannot read {}: {err}", dir.display()))?;
    for entry in read_dir {
        let entry =
            entry.map_err(|err| format!("cannot read entry in {}: {err}", dir.display()))?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            return Err(format!("non-UTF-8 file name inside {}", dir.display()));
        };
        if matches!(
            name_str,
            "node_modules" | "dist" | ".git" | "test" | ".DS_Store" | "Thumbs.db"
        ) {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|err| format!("cannot stat {}: {err}", path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "symlinks are not allowed in source bundles: {name_str}"
            ));
        }
        if meta.is_dir() {
            collect_source_files(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|err| format!("path strip error: {err}"))?;
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let bytes =
                fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
            out.push((rel_posix, bytes));
        }
    }
    Ok(())
}

/// Runs `flash bundle [folder] --out <file>` to produce a deterministic source bundle file.
pub fn run_bundle_args(rest: &[String]) -> i32 {
    const USAGE: &str = "usage: flash bundle [folder] --out <file>";
    let mut folder: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = &rest[idx];
        if arg == "--out" {
            let Some(next) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            out = Some(PathBuf::from(next));
            idx += 2;
        } else if arg == "--help" || arg == "-h" {
            println!("{USAGE}");
            return 0;
        } else if folder.is_none() && !arg.starts_with('-') {
            folder = Some(PathBuf::from(arg));
            idx += 1;
        } else {
            eprintln!("{USAGE}");
            return 2;
        }
    }
    let Some(out_path) = out else {
        eprintln!("{USAGE}");
        return 2;
    };
    let dir = folder.unwrap_or_else(|| PathBuf::from("."));
    match encode_source_bundle(&dir) {
        Ok((bytes, summary)) => {
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
                && let Err(err) = fs::create_dir_all(parent)
            {
                eprintln!("flash bundle: cannot create output dir: {err}");
                return 1;
            }
            if let Err(err) = fs::write(&out_path, &bytes) {
                eprintln!("flash bundle: cannot write {}: {err}", out_path.display());
                return 1;
            }
            println!(
                "ok: wrote {} ({} files, {} bytes, sha256 {})",
                out_path.display(),
                summary.files,
                summary.bytes,
                summary.sha256
            );
            0
        }
        Err(err) => {
            eprintln!("flash bundle: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    #[test]
    fn build_report_serializes_as_store_report() {
        let findings = vec![
            CheckFinding::error("manifest/api", "plugin.json", 3, 1, "bad api"),
            CheckFinding::warning("sdk/stale", "flash/index.d.ts", 0, 0, "stale"),
        ];
        let report = build_report(&findings, None);
        let json = serde_json::to_vec(&report).unwrap();
        let parsed: Report = serde_json::from_slice(&json).unwrap();
        assert_eq!(parsed.errors, 1);
        assert_eq!(parsed.warnings, 1);
        assert_eq!(parsed.findings.len(), 2);
        assert_eq!(parsed.findings[0].severity, WireSeverity::Error);
        assert_eq!(parsed.findings[1].severity, WireSeverity::Warning);
    }

    #[test]
    fn encode_source_bundle_excludes_dev_folders_and_is_deterministic() {
        let scratch = Scratch::new("cli-report", "bundle");
        let dir = scratch.path();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(dir.join("test")).unwrap();
        fs::write(dir.join("plugin.json"), b"{}\n").unwrap();
        fs::write(dir.join("src/index.ts"), b"export default {};\n").unwrap();
        fs::write(dir.join("node_modules/pkg/index.js"), b"ignored").unwrap();
        fs::write(dir.join("test/a.test.mjs"), b"ignored").unwrap();

        let (bytes_a, summary_a) = encode_source_bundle(dir).unwrap();
        let (bytes_b, summary_b) = encode_source_bundle(dir).unwrap();
        assert_eq!(bytes_a, bytes_b);
        assert_eq!(summary_a, summary_b);
        assert_eq!(summary_a.files, 2);
        assert_eq!(summary_a.sha256.len(), 64);
    }
}
