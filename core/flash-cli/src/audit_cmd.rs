//! `flash audit [--format text|json] [package-folder]`: audits a built WASM box package using
//! `Tier::Box` rules plus Wasmtime compile/import verification via `flash-box`.

use std::path::Path;

use flash_plugin_check::{Finding, Tier, check};

use crate::build_cmd::verify_wasm_with_flash_box;
use crate::check_cmd::TempDir;
use crate::report::{OutputFormat, emit_json_error, emit_json_report};

/// Runs `flash audit` on `folder`, printing text or store JSON [`flash_types::store::Report`].
///
/// In `--format json` mode, never returns exit code `2` (reserved by the store worker for CLI
/// usage errors).
pub fn run_audit(folder: &Path, format: OutputFormat) -> i32 {
    let mut outcome = match check(folder, Tier::Box) {
        Ok(outcome) => outcome,
        Err(err) => {
            return match format {
                OutputFormat::Json => emit_json_error(
                    "audit/read",
                    "",
                    format!("cannot read package folder: {err}"),
                ),
                OutputFormat::Text => {
                    eprintln!("flash audit: cannot read folder: {err}");
                    2
                }
            };
        }
    };

    let wasm_path = folder.join("plugin.wasm");
    if wasm_path.is_file() && outcome.error_count() == 0 {
        match TempDir::new("flash-audit") {
            Ok(temp) => {
                if let Err(finding) = verify_wasm_with_flash_box(temp.path(), &wasm_path) {
                    outcome.findings.push(finding);
                    Finding::sort(&mut outcome.findings);
                }
            }
            Err(err) => {
                outcome.findings.push(Finding::error(
                    "audit/temp",
                    "",
                    0,
                    0,
                    format!("cannot create temporary folder: {err}"),
                ));
                Finding::sort(&mut outcome.findings);
            }
        }
    }

    match format {
        OutputFormat::Json => emit_json_report(&outcome.findings, None),
        OutputFormat::Text => {
            for finding in &outcome.findings {
                println!("{finding}");
            }
            println!("{}", outcome.summary_line());
            i32::from(outcome.error_count() > 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    #[test]
    fn audit_empty_folder_returns_non_usage_exit_in_json_mode() {
        let scratch = Scratch::new("cli-audit", "empty");
        let code = run_audit(scratch.path(), OutputFormat::Json);
        assert_eq!(code, 1);
    }
}
