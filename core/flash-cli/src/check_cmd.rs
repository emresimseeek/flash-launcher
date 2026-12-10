//! `flash check [folder]`: runs the shared rule set at `Tier::Author`, checks the vendored SDK
//! copy and `package.json` imports for Node plugins, and runs `tsc` for `.ts`/`.mts` plugins.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use flash_plugin_check::{
    Finding, MIN_TYPESCRIPT_VERSION_STR, TYPESCRIPT_VERSION, Tier, TypeScriptFound, check_env_dts,
    check_for_os, check_package_imports, check_sdk_copy, find_typescript, needs_tsc,
    parse_tsc_output, should_check_sdk,
};
use flash_plugin_host::{NodeFound, OnceProbe, SpawnSpec, run_once};
use flash_plugin_protocol::Limits;
use flash_plugin_protocol::message::Os;
use flash_types::store::Version;

use crate::node::resolve_node;
use crate::report::{OutputFormat, emit_json_error, emit_json_report, encode_source_bundle};
use crate::sdk_files::SDK_FILES;

/// Maximum wall time for a single `tsc` invocation.
const TSC_RUN_MS: u64 = 60_000;

/// Maximum combined stdout+stderr bytes captured from `tsc`.
const TSC_OUTPUT_BYTES: usize = 1024 * 1024;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Guard that creates a unique temp folder for the CLI and deletes it on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> std::io::Result<TempDir> {
        let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(TempDir { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Options for `flash check`.
#[derive(Debug, Clone)]
pub struct CheckOptions {
    pub is_box: bool,
    pub store: bool,
    pub source_only: bool,
    pub format: OutputFormat,
    pub target_os: Option<Os>,
    pub previous: Option<PathBuf>,
}

/// Runs `flash check` on `folder`, printing findings and summary (or store JSON report) to stdout.
pub fn run_check(folder: &Path, opts: &CheckOptions) -> i32 {
    let tier = if opts.is_box { Tier::Box } else { Tier::Author };
    let mut outcome = match check_for_os(folder, tier, opts.target_os) {
        Ok(outcome) => outcome,
        Err(err) => {
            return match opts.format {
                OutputFormat::Json => {
                    emit_json_error("check/read", "", format!("cannot read folder: {err}"))
                }
                OutputFormat::Text => {
                    eprintln!("flash check: cannot read folder: {err}");
                    2
                }
            };
        }
    };

    if opts.source_only && folder.join("node_modules").exists() {
        outcome.findings.push(Finding::error(
            "store/node-modules",
            "node_modules",
            0,
            0,
            "source submissions must not include node_modules",
        ));
        Finding::sort(&mut outcome.findings);
    }

    if !opts.is_box
        && let Some(manifest) = outcome.manifest.clone()
    {
        if should_check_sdk(folder, &manifest) {
            outcome.findings.extend(check_sdk_copy(folder, SDK_FILES));
            outcome.findings.extend(check_env_dts(folder, &manifest));
            outcome.findings.extend(check_package_imports(folder));
        }
        if needs_tsc(&manifest) {
            outcome.findings.extend(run_tsc_check(folder));
        }
        if let Some(prev_path) = opts.previous.as_deref() {
            outcome.findings.extend(check_previous_manifest(
                &manifest.id,
                &manifest.version,
                prev_path,
            ));
        }
        Finding::sort(&mut outcome.findings);
    }

    let bundle = if opts.store && outcome.error_count() == 0 {
        match encode_source_bundle(folder) {
            Ok((_, summary)) => Some(summary),
            Err(err) => {
                outcome
                    .findings
                    .push(Finding::error("store/bundle", "", 0, 0, err));
                Finding::sort(&mut outcome.findings);
                None
            }
        }
    } else {
        None
    };

    match opts.format {
        OutputFormat::Json => emit_json_report(&outcome.findings, bundle),
        OutputFormat::Text => {
            for finding in &outcome.findings {
                println!("{finding}");
            }
            println!("{}", outcome.summary_line());
            i32::from(outcome.error_count() > 0)
        }
    }
}

fn check_previous_manifest(id: &str, version: &str, prev_path: &Path) -> Vec<Finding> {
    let Ok(raw) = fs::read_to_string(prev_path) else {
        return vec![Finding::error(
            "compat/previous-read",
            "plugin.json",
            0,
            0,
            format!("cannot read previous manifest {}", prev_path.display()),
        )];
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return vec![Finding::error(
            "compat/previous-json",
            "plugin.json",
            0,
            0,
            "previous manifest is not valid JSON",
        )];
    };
    let mut findings = Vec::new();
    if let Some(prev_id) = val.get("id").and_then(serde_json::Value::as_str)
        && prev_id != id
    {
        findings.push(Finding::error(
            "compat/id-changed",
            "plugin.json",
            0,
            0,
            format!("plugin id changed from {prev_id} to {id}"),
        ));
    }
    if let Some(prev_ver_str) = val.get("version").and_then(serde_json::Value::as_str) {
        match (Version::parse(prev_ver_str), Version::parse(version)) {
            (Ok(prev_v), Ok(cur_v)) if cur_v <= prev_v => {
                findings.push(Finding::error(
                    "compat/version-not-bumped",
                    "plugin.json",
                    0,
                    0,
                    format!("version {version} must be greater than previous {prev_ver_str}"),
                ));
            }
            _ => {}
        }
    }
    findings
}

fn run_tsc_check(folder: &Path) -> Vec<Finding> {
    let node = match find_cli_node() {
        Ok(node) => node,
        Err(finding) => return vec![finding],
    };
    let tsc_bin = match find_typescript(folder) {
        TypeScriptFound::Ok(bin) => bin,
        TypeScriptFound::Missing => {
            return vec![Finding::error(
                "ts/missing",
                "",
                0,
                0,
                format!(
                    "typescript {MIN_TYPESCRIPT_VERSION_STR}+ not found in node_modules (recommended: {TYPESCRIPT_VERSION})"
                ),
            )];
        }
        TypeScriptFound::WrongVersion(got) => {
            return vec![Finding::error(
                "ts/version",
                "",
                0,
                0,
                format!(
                    "typescript {got} is older than {MIN_TYPESCRIPT_VERSION_STR} (recommended: {TYPESCRIPT_VERSION})"
                ),
            )];
        }
    };
    invoke_tsc(folder, node, tsc_bin)
}

fn find_cli_node() -> Result<PathBuf, Finding> {
    let probe = OnceProbe::new();
    let flash_node = std::env::var_os("FLASH_NODE");
    let path_env = std::env::var_os("PATH");
    match resolve_node(
        flash_node.as_deref(),
        path_env.as_deref(),
        &probe,
        &Limits::default(),
    ) {
        NodeFound::Found(path) => Ok(path),
        NodeFound::NoNode => Err(Finding::error(
            "ts/node",
            "",
            0,
            0,
            "Node.js 24.12 or newer is required",
        )),
        NodeFound::OldNode(ver) => Err(Finding::error(
            "ts/node",
            "",
            0,
            0,
            format!("Node.js {ver} is older than 24.12"),
        )),
    }
}

fn invoke_tsc(folder: &Path, node: PathBuf, tsc_bin: PathBuf) -> Vec<Finding> {
    let spec = SpawnSpec {
        program: node,
        args: vec![
            tsc_bin.into_os_string(),
            OsString::from("-p"),
            folder.as_os_str().to_os_string(),
            OsString::from("--noEmit"),
            OsString::from("--erasableSyntaxOnly"),
            OsString::from("--verbatimModuleSyntax"),
            OsString::from("--pretty"),
            OsString::from("false"),
        ],
        cwd: folder.to_path_buf(),
    };

    let Ok(run) = run_once(&spec, Duration::from_millis(TSC_RUN_MS), TSC_OUTPUT_BYTES) else {
        return vec![Finding::error("ts/TS0", "", 0, 0, "failed to start tsc")];
    };

    if run.is_timed_out {
        return vec![Finding::error(
            "ts/TS0",
            "",
            0,
            0,
            "tsc did not finish within 60 seconds",
        )];
    }

    let mut findings = parse_tsc_output(&run.output, run.exit_code);
    if run.is_truncated {
        findings.push(Finding::error(
            "ts/TS0",
            "",
            0,
            0,
            "tsc's output was cut at 1 MiB",
        ));
    }
    findings
}
