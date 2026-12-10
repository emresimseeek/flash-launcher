//! `flash test`: run a plugin's Node `--test` suite with `FLASH_CLI` wired automatically.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flash_plugin_host::{NodeFound, OnceProbe};
use flash_plugin_protocol::Limits;

use crate::node::resolve_node;
use crate::paths::canonical_current_exe;

const USAGE: &str = "usage: flash test [folder] [--box] [--watch] [-- <node --test args>]";

/// Parses arguments and runs `flash test`.
pub fn run_test_args(rest: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut is_box = false;
    let mut watch = false;
    let mut extra: Vec<String> = Vec::new();

    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        if arg == "--" {
            extra.extend(rest[idx + 1..].iter().cloned());
            break;
        }
        match arg {
            "--box" => {
                is_box = true;
                idx += 1;
            }
            "--watch" | "-w" => {
                watch = true;
                idx += 1;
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
    run_test(&dir, is_box, watch, &extra)
}

fn run_test(folder: &Path, is_box: bool, watch: bool, extra: &[String]) -> i32 {
    if !folder.is_dir() {
        eprintln!("flash test: folder does not exist: {}", folder.display());
        return 2;
    }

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
        NodeFound::NoNode => {
            eprintln!("flash test: Node.js 24.12 or newer is required");
            return 1;
        }
        NodeFound::OldNode(ver) => {
            eprintln!("flash test: Node.js {ver} is older than 24.12");
            return 1;
        }
    };

    let files = discover_test_files(folder, is_box);
    if files.is_empty() {
        eprintln!(
            "flash test: no test files found under {}",
            folder.join("test").display()
        );
        return 1;
    }

    let mut cmd = Command::new(&node);
    cmd.current_dir(folder);
    if let Some(cli) = canonical_current_exe() {
        cmd.env("FLASH_CLI", cli);
    }
    if is_box {
        cmd.env("FLASH_TEST_BOX", "1");
    }
    cmd.arg("--test");
    if watch {
        cmd.arg("--watch");
    }
    for arg in extra {
        cmd.arg(arg);
    }
    for file in files {
        cmd.arg(OsString::from(file));
    }

    match cmd.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("flash test: failed to start node: {err}");
            1
        }
    }
}

fn discover_test_files(folder: &Path, prefer_box: bool) -> Vec<PathBuf> {
    let test_dir = folder.join("test");
    if !test_dir.is_dir() {
        return Vec::new();
    }
    let mut all = Vec::new();
    collect_tests(&test_dir, &mut all);
    all.sort();
    if prefer_box {
        let box_only: Vec<PathBuf> = all
            .iter()
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains(".box.test."))
            })
            .cloned()
            .collect();
        if !box_only.is_empty() {
            return box_only;
        }
    }
    all
}

fn collect_tests(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_tests(&path, out);
        } else if is_test_file(&path) {
            out.push(path);
        }
    }
}

fn is_test_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.ends_with(".test.mts")
        || name.ends_with(".test.ts")
        || name.ends_with(".test.mjs")
        || name.ends_with(".test.js")
}
