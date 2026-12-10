//! `flash build [folder] [--out <dir>]`: compiles a TypeScript/JavaScript plugin into a
//! sandboxed WebAssembly component (`plugin.wasm`) using pinned `jco`.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::time::Duration;

use flash_plugin_check::box_check::{JCO_FLAGS, JCO_VERSION, JcoFound, find_jco};
use flash_plugin_check::{Finding, Tier, check};
use flash_plugin_host::once::run_compile_once;
use flash_plugin_host::{NodeFound, OnceProbe, SpawnSpec, run_once};
use flash_plugin_protocol::Limits;

use crate::check_cmd::TempDir;
use crate::node::resolve_node;
use crate::paths::find_box_helper;
use crate::report::{OutputFormat, emit_json_error, emit_json_report};

const BUILD_RUN_MS: u64 = 120_000;
const BUILD_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const BOX_ADAPTER_TS: &str = include_str!("../../../sdk/box/box.mts");
const BOX_WIT: &str = include_str!("../../../sdk/box/plugin.wit");
const BOX_ROLLDOWN_CONFIG: &str = r#"export default {
  external: ["flash:plugin/host@1.0.0"],
  plugins: [
    {
      name: "flash-box-globals",
      options(opts) {
        if (opts.transform && opts.transform.inject) {
          for (const key of [
            "console",
            "fetch",
            "Headers",
            "Response",
            "Request",
            "ReadableStream",
            "WritableStream",
            "TransformStream",
            "Blob",
            "File",
            "setTimeout",
            "clearTimeout",
            "setInterval",
            "clearInterval",
            "setImmediate",
            "clearImmediate",
            "AbortController",
            "AbortSignal",
          ]) {
            delete opts.transform.inject[key];
          }
        }
        return opts;
      },
    },
  ],
};
"#;

fn find_build_tools(
    folder: &Path,
    format: OutputFormat,
) -> Result<(std::path::PathBuf, std::path::PathBuf), i32> {
    let probe = OnceProbe::new();
    let flash_node = std::env::var_os("FLASH_NODE");
    let path_env = std::env::var_os("PATH");
    let node = match resolve_node(
        flash_node.as_deref(),
        path_env.as_deref(),
        &probe,
        &Limits::default(),
    ) {
        NodeFound::Found(path) => path,
        NodeFound::NoNode | NodeFound::OldNode(_) => {
            return Err(emit_build_error(
                format,
                "build/node",
                "Node.js 24.12 or newer is required",
            ));
        }
    };
    let jco = match find_jco(folder) {
        JcoFound::Found { cli_path, .. } => cli_path,
        JcoFound::Missing => {
            return Err(emit_build_error(
                format,
                "build/jco-missing",
                format!("install @bytecodealliance/jco@{JCO_VERSION} to build box plugins"),
            ));
        }
        JcoFound::WrongVersion { found } => {
            return Err(emit_build_error(
                format,
                "build/jco-version",
                format!("jco {found} does not match pinned {JCO_VERSION}"),
            ));
        }
    };
    Ok((node, jco))
}

fn emit_build_error(format: OutputFormat, rule: &str, msg: impl Into<String>) -> i32 {
    let msg = msg.into();
    match format {
        OutputFormat::Json => emit_json_error(rule, "", msg),
        OutputFormat::Text => {
            println!("{}", Finding::error(rule, "", 0, 0, msg));
            1
        }
    }
}

struct StagedInputs {
    wit: std::path::PathBuf,
    entry: std::path::PathBuf,
    bundle_config: std::path::PathBuf,
}

fn stage_build_inputs(
    folder: &Path,
    stage: &Path,
    out_dir: &Path,
    main_rel: &str,
    format: OutputFormat,
) -> Result<StagedInputs, i32> {
    let wit = stage.join("plugin.wit");
    let entry = stage.join("entry.mts");
    let bundle_config = stage.join("rolldown.config.mjs");
    let abs_main =
        fs::canonicalize(folder.join(main_rel)).unwrap_or_else(|_| folder.join(main_rel));
    let wrapper = format!(
        "import plugin from {:?};\n{BOX_ADAPTER_TS}\nexport const {{ dispatch, notify }} = createBoxAdapter(plugin);\n",
        abs_main.to_string_lossy()
    );
    if fs::write(&wit, BOX_WIT).is_err()
        || fs::write(&entry, wrapper).is_err()
        || fs::write(&bundle_config, BOX_ROLLDOWN_CONFIG).is_err()
        || fs::create_dir_all(out_dir).is_err()
    {
        return Err(match format {
            OutputFormat::Json => emit_json_error("build/stage", "", "failed to stage build files"),
            OutputFormat::Text => {
                eprintln!("flash build: failed to stage build files");
                2
            }
        });
    }
    Ok(StagedInputs {
        wit,
        entry,
        bundle_config,
    })
}

/// Runs `flash build [folder] [--out <dir>] [--format text|json]`.
pub fn run_build(folder: &Path, out_override: Option<&Path>, format: OutputFormat) -> i32 {
    if let Err(code) = check_author_folder(folder, format) {
        return code;
    }
    let out_dir = out_override.map_or_else(|| folder.join("dist"), Path::to_path_buf);
    let Ok(temp) = TempDir::new("flash-build") else {
        return match format {
            OutputFormat::Json => {
                emit_json_error("build/temp", "", "cannot create temporary folder")
            }
            OutputFormat::Text => {
                eprintln!("flash build: cannot create temporary folder");
                2
            }
        };
    };
    let (node, jco) = match find_build_tools(folder, format) {
        Ok(tools) => tools,
        Err(code) => return code,
    };
    let (manifest_json, main_rel) = match read_source_manifest(folder, format) {
        Ok(v) => v,
        Err(code) => return code,
    };

    let stage = temp.path();
    let staged = match stage_build_inputs(folder, stage, &out_dir, &main_rel, format) {
        Ok(s) => s,
        Err(code) => return code,
    };

    let wasm_out = out_dir.join("plugin.wasm");
    if let Err(code) = invoke_jco(folder, node, jco, &staged, &wasm_out, format) {
        return code;
    }
    if fs::read_to_string(&staged.wit).ok().as_deref() != Some(BOX_WIT) {
        return emit_build_error(
            format,
            "build/import",
            "jco componentize modified the WIT world; unexpected host import",
        );
    }
    if let Err(finding) = verify_wasm_with_flash_box(stage, &wasm_out) {
        return match format {
            OutputFormat::Json => emit_json_report(&[finding], None),
            OutputFormat::Text => {
                println!("{finding}");
                1
            }
        };
    }
    let store_strict = format == OutputFormat::Json;
    if let Err(err) = write_box_package_manifest(folder, &out_dir, &manifest_json, store_strict) {
        return match format {
            OutputFormat::Json => emit_json_error("build/manifest", "", err.to_string()),
            OutputFormat::Text => {
                eprintln!("flash build: {err}");
                2
            }
        };
    }

    let outcome = match check(&out_dir, Tier::Box) {
        Ok(o) => o,
        Err(err) => {
            return match format {
                OutputFormat::Json => emit_json_error(
                    "build/post-check",
                    "",
                    format!("post-build check failed: {err}"),
                ),
                OutputFormat::Text => {
                    eprintln!("flash build: post-build check failed: {err}");
                    2
                }
            };
        }
    };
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

fn check_author_folder(folder: &Path, format: OutputFormat) -> Result<(), i32> {
    let author = match check(folder, Tier::Author) {
        Ok(o) => o,
        Err(err) => {
            return Err(match format {
                OutputFormat::Json => {
                    emit_json_error("build/read", "", format!("cannot read folder: {err}"))
                }
                OutputFormat::Text => {
                    eprintln!("flash build: cannot read folder: {err}");
                    2
                }
            });
        }
    };
    if author.error_count() > 0 {
        return Err(match format {
            OutputFormat::Json => emit_json_report(&author.findings, None),
            OutputFormat::Text => {
                for finding in &author.findings {
                    println!("{finding}");
                }
                println!("{}", author.summary_line());
                1
            }
        });
    }
    Ok(())
}

fn read_source_manifest(
    folder: &Path,
    format: OutputFormat,
) -> Result<(serde_json::Value, String), i32> {
    let manifest_path = folder.join("plugin.json");
    let Ok(manifest_text) = fs::read_to_string(&manifest_path) else {
        return Err(emit_build_error(
            format,
            "manifest/missing",
            "missing plugin.json",
        ));
    };
    let Ok(manifest_json) = serde_json::from_str::<serde_json::Value>(&manifest_text) else {
        return Err(emit_build_error(
            format,
            "manifest/json",
            "invalid plugin.json",
        ));
    };
    let Some(main_rel) = manifest_json
        .get("main")
        .and_then(serde_json::Value::as_str)
        .map(ToOwned::to_owned)
    else {
        return Err(emit_build_error(
            format,
            "manifest/main",
            "plugin.json must specify `main` for source builds",
        ));
    };
    Ok((manifest_json, main_rel))
}

/// Verifies a compiled `plugin.wasm` component with the `flash-box` helper when available.
pub(crate) fn verify_wasm_with_flash_box(stage: &Path, wasm_out: &Path) -> Result<(), Finding> {
    let Some(helper) = find_box_helper() else {
        eprintln!(
            "flash build: warning: flash-box helper not found; skipped Wasmtime compile check"
        );
        return Ok(());
    };
    let wasm_bytes = fs::read(wasm_out).map_err(|err| {
        Finding::error(
            "build/wasm-read",
            "plugin.wasm",
            0,
            0,
            format!("failed to read plugin.wasm: {err}"),
        )
    })?;
    let run = run_compile_once(
        &helper,
        &wasm_bytes,
        stage,
        Duration::from_millis(BUILD_RUN_MS),
        flash_plugin_protocol::limits::BOX_CWASM_BYTES,
    )
    .map_err(|err| {
        Finding::error(
            "build/failed",
            "plugin.wasm",
            0,
            0,
            format!("failed to run flash-box compile: {err}"),
        )
    })?;
    if run.is_timed_out || run.exit_code != Some(0) {
        let msg = run.stderr.trim();
        let rule = if msg.to_ascii_lowercase().contains("import") {
            "build/import"
        } else {
            "build/failed"
        };
        return Err(Finding::error(
            rule,
            "plugin.wasm",
            0,
            0,
            format!("flash-box compile failed: {msg}"),
        ));
    }
    Ok(())
}

fn invoke_jco(
    folder: &Path,
    node: std::path::PathBuf,
    jco: std::path::PathBuf,
    staged: &StagedInputs,
    wasm_out: &Path,
    format: OutputFormat,
) -> Result<(), i32> {
    let mut args: Vec<OsString> = vec![jco.into_os_string()];
    for flag in JCO_FLAGS {
        args.push(OsString::from(flag));
    }
    args.extend([
        OsString::from("--bundle"),
        OsString::from("--bundle-config"),
        staged.bundle_config.as_os_str().to_os_string(),
        staged.entry.as_os_str().to_os_string(),
        OsString::from("--wit"),
        staged.wit.as_os_str().to_os_string(),
        OsString::from("--world-name"),
        OsString::from("plugin"),
        OsString::from("-o"),
        wasm_out.as_os_str().to_os_string(),
    ]);

    let spec = SpawnSpec {
        program: node,
        args,
        cwd: folder.to_path_buf(),
    };
    let run = match run_once(
        &spec,
        Duration::from_millis(BUILD_RUN_MS),
        BUILD_OUTPUT_BYTES,
    ) {
        Ok(res) => res,
        Err(err) => {
            return Err(emit_build_error(
                format,
                "build/failed",
                format!("failed to run jco: {err}"),
            ));
        }
    };
    if run.is_timed_out || run.exit_code != Some(0) {
        return Err(emit_build_error(
            format,
            "build/failed",
            format!("jco componentize failed: {}", run.output.trim()),
        ));
    }
    Ok(())
}

fn copy_optional_asset(src_dir: &Path, out_dir: &Path, rel: &str) -> std::io::Result<()> {
    let src = src_dir.join(rel);
    if !src.is_file() {
        return Ok(());
    }
    let dst = out_dir.join(rel);
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dst)?;
    Ok(())
}

fn write_box_package_manifest(
    src_dir: &Path,
    out_dir: &Path,
    src_manifest: &serde_json::Value,
    store_strict: bool,
) -> std::io::Result<()> {
    let mut pkg = src_manifest.clone();
    if let Some(obj) = pkg.as_object_mut() {
        obj.remove("runtime");
        obj.remove("main");
        obj.remove("exec");
        if let Some(icon) = obj.get("icon").and_then(serde_json::Value::as_str) {
            copy_optional_asset(src_dir, out_dir, icon)?;
        }
        if !store_strict
            && let Some(menu_icon) = obj
                .get("menuBar")
                .and_then(serde_json::Value::as_object)
                .and_then(|mb| mb.get("icon"))
                .and_then(serde_json::Value::as_str)
        {
            copy_optional_asset(src_dir, out_dir, menu_icon)?;
        }
    }
    if !store_strict {
        copy_optional_asset(src_dir, out_dir, "help.md")?;
    }
    let text = serde_json::to_string_pretty(&pkg).map_err(std::io::Error::other)?;
    fs::write(out_dir.join("plugin.json"), format!("{text}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    #[test]
    fn write_box_package_manifest_copies_icon_menu_bar_icon_and_help_md() {
        let scratch = Scratch::new("build-cmd", "assets");
        let src = scratch.path().join("src");
        let out = scratch.path().join("out");
        fs::create_dir_all(src.join("assets")).unwrap();
        fs::create_dir_all(&out).unwrap();
        fs::write(src.join("icon.png"), b"icon-bytes").unwrap();
        fs::write(src.join("assets/tray.png"), b"tray-bytes").unwrap();
        fs::write(src.join("help.md"), "# Help\n").unwrap();

        let manifest = serde_json::json!({
            "id": "acme/demo",
            "name": "Demo",
            "version": "1.0.0",
            "api": "1.0",
            "runtime": "node",
            "main": "main.ts",
            "icon": "icon.png",
            "menuBar": { "icon": "assets/tray.png" }
        });
        write_box_package_manifest(&src, &out, &manifest, false).unwrap();

        assert_eq!(fs::read(out.join("icon.png")).unwrap(), b"icon-bytes");
        assert_eq!(
            fs::read(out.join("assets/tray.png")).unwrap(),
            b"tray-bytes"
        );
        assert_eq!(fs::read_to_string(out.join("help.md")).unwrap(), "# Help\n");
        let pkg: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(out.join("plugin.json")).unwrap()).unwrap();
        assert!(pkg.get("runtime").is_none());
        assert!(pkg.get("main").is_none());
        assert_eq!(pkg["menuBar"]["icon"], "assets/tray.png");
    }
}
