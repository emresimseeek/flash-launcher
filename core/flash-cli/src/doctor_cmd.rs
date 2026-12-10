//! `flash doctor`: environment diagnostics for plugin authors.

use std::path::{Path, PathBuf};

use flash_plugin_check::{
    JCO_VERSION, JcoFound, MIN_TYPESCRIPT_VERSION_STR, TYPESCRIPT_VERSION, TypeScriptFound,
    find_jco, find_typescript,
};
use flash_plugin_host::{NodeFound, OnceProbe};
use flash_plugin_protocol::Limits;

use crate::node::resolve_node;
use crate::paths::{
    canonical_current_exe, config_path, find_box_helper, find_on_path, read_developer_mode,
    resolve_data_dir,
};

const USAGE: &str = "usage: flash doctor [--data-dir <dir>] [folder]";

/// Parses arguments and runs `flash doctor`.
pub fn run_doctor_args(rest: &[String]) -> i32 {
    let mut data_dir: Option<PathBuf> = None;
    let mut folder: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        match arg {
            "--data-dir" => {
                let Some(val) = rest.get(idx + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                data_dir = Some(PathBuf::from(val));
                idx += 2;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return 0;
            }
            other if folder.is_none() && !other.starts_with('-') => {
                folder = Some(PathBuf::from(other));
                idx += 1;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }
    let dir = folder.unwrap_or_else(|| PathBuf::from("."));
    run_doctor(&dir, data_dir.as_deref())
}

fn run_doctor(folder: &Path, explicit_data_dir: Option<&Path>) -> i32 {
    let mut failed = 0_usize;

    // 1. CLI & PATH
    let bin_name = if cfg!(windows) { "flash.exe" } else { "flash" };
    match canonical_current_exe() {
        Some(exe) => println!("[ok]   flash CLI: {}", exe.display()),
        None => println!("[warn] flash CLI: executable path unknown"),
    }
    match find_on_path(bin_name) {
        Some(path) => println!("[ok]   PATH: {bin_name} resolved at {}", path.display()),
        None => println!(
            "[warn] PATH: `{bin_name}` not found on PATH (run `flash install-cli` to link it)"
        ),
    }

    // 2. flash-box helper
    match find_box_helper() {
        Some(helper) => println!("[ok]   flash-box: {}", helper.display()),
        None => println!(
            "[warn] flash-box: helper not found next to flash (needed for --box verification)"
        ),
    }

    // 3. Node.js >= 24.12
    let probe = OnceProbe::new();
    let flash_node = std::env::var_os("FLASH_NODE");
    let path_env = std::env::var_os("PATH");
    match resolve_node(
        flash_node.as_deref(),
        path_env.as_deref(),
        &probe,
        &Limits::default(),
    ) {
        NodeFound::Found(path) => println!("[ok]   Node.js: {} (>= 24.12)", path.display()),
        NodeFound::NoNode => {
            println!("[fail] Node.js: not found (Node.js 24.12 or newer is required)");
            failed += 1;
        }
        NodeFound::OldNode(ver) => {
            println!("[fail] Node.js: found {ver}, but 24.12 or newer is required");
            failed += 1;
        }
    }

    // 4. TypeScript >= 5.8
    match find_typescript(folder) {
        TypeScriptFound::Ok(tsc) => {
            println!(
                "[ok]   TypeScript: {} (>= {MIN_TYPESCRIPT_VERSION_STR})",
                tsc.display()
            );
        }
        TypeScriptFound::Missing => {
            println!(
                "[warn] TypeScript: not found in node_modules (run `npm i -D typescript` or `typescript@{TYPESCRIPT_VERSION}`)"
            );
        }
        TypeScriptFound::WrongVersion(got) => {
            println!(
                "[fail] TypeScript: found {got}, but {MIN_TYPESCRIPT_VERSION_STR}+ is required (recommended: {TYPESCRIPT_VERSION})"
            );
            failed += 1;
        }
    }

    // 5. jco
    match find_jco(folder) {
        JcoFound::Found { cli_path, .. } => {
            println!("[ok]   jco: {} ({JCO_VERSION})", cli_path.display());
        }
        JcoFound::Missing => {
            println!(
                "[warn] jco: not found in node_modules (needed for `flash build`: `npm i -D --save-exact @bytecodealliance/jco@{JCO_VERSION}`)"
            );
        }
        JcoFound::WrongVersion { found } => {
            println!("[warn] jco: found {found}, expected {JCO_VERSION} for `flash build`");
        }
    }

    // 6. Developer mode in config.toml
    match resolve_data_dir(explicit_data_dir) {
        Some(data) => {
            let cfg = config_path(&data);
            if read_developer_mode(&data) {
                println!("[ok]   developer_mode: enabled ({})", cfg.display());
            } else {
                println!(
                    "[warn] developer_mode: off in {} (enable `core.developer_mode = true` for Local Plugins and logs)",
                    cfg.display()
                );
            }
        }
        None => println!("[warn] developer_mode: could not locate Flash data directory"),
    }

    i32::from(failed > 0)
}
