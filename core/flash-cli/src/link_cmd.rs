//! `flash install-cli`: install a symlink (macOS/Linux) or report App Execution Alias (Windows).

use std::fs;
use std::path::{Path, PathBuf};

use crate::paths::canonical_current_exe;
#[cfg(windows)]
use crate::paths::find_on_path;

const USAGE: &str = "usage: flash install-cli [--dir <dir>] [--force]";

/// Parses arguments and runs `flash install-cli`.
pub fn run_install_cli_args(rest: &[String]) -> i32 {
    let mut explicit_dir: Option<PathBuf> = None;
    let mut force = false;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        match arg {
            "--dir" => {
                let Some(val) = rest.get(idx + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                explicit_dir = Some(PathBuf::from(val));
                idx += 2;
            }
            "--force" | "-f" => {
                force = true;
                idx += 1;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return 0;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }

    let Some(exe) = canonical_current_exe() else {
        eprintln!("flash install-cli: could not determine executable path");
        return 1;
    };

    install_cli(&exe, explicit_dir.as_deref(), force)
}

#[cfg(unix)]
fn install_cli(exe: &Path, explicit_dir: Option<&Path>, force: bool) -> i32 {
    use std::os::unix::fs::symlink;

    let target_dir = match explicit_dir {
        Some(dir) => dir.to_path_buf(),
        None => choose_default_unix_bin_dir(),
    };
    if let Err(err) = fs::create_dir_all(&target_dir) {
        eprintln!(
            "flash install-cli: cannot create {}: {err}",
            target_dir.display()
        );
        return 1;
    }

    let link_path = target_dir.join("flash");
    if let Ok(meta) = fs::symlink_metadata(&link_path) {
        if meta.file_type().is_symlink() || force {
            if let Err(err) = fs::remove_file(&link_path) {
                eprintln!(
                    "flash install-cli: cannot replace {}: {err}",
                    link_path.display()
                );
                return 1;
            }
        } else {
            eprintln!(
                "flash install-cli: {} already exists and is not a symlink (pass --force to replace)",
                link_path.display()
            );
            return 1;
        }
    }

    if let Err(err) = symlink(exe, &link_path) {
        eprintln!(
            "flash install-cli: cannot link {} -> {}: {err}",
            link_path.display(),
            exe.display()
        );
        return 1;
    }

    println!("Installed {} -> {}", link_path.display(), exe.display());
    if !dir_on_path(&target_dir) {
        println!(
            "Note: {} is not on PATH. Add it to your shell profile:\n  export PATH=\"{}:$PATH\"",
            target_dir.display(),
            target_dir.display()
        );
    }
    0
}

#[cfg(unix)]
fn choose_default_unix_bin_dir() -> PathBuf {
    let usr_local = PathBuf::from("/usr/local/bin");
    if usr_local.is_dir() && is_dir_writable(&usr_local) {
        return usr_local;
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local").join("bin");
    }
    usr_local
}

#[cfg(unix)]
fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".flash-cli-probe-{}", std::process::id()));
    if fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok()
    {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

#[cfg(windows)]
fn install_cli(exe: &Path, explicit_dir: Option<&Path>, force: bool) -> i32 {
    if let Some(dir) = explicit_dir {
        if let Err(err) = fs::create_dir_all(dir) {
            eprintln!("flash install-cli: cannot create {}: {err}", dir.display());
            return 1;
        }
        let dst = dir.join("flash.exe");
        if dst.exists() && !force {
            eprintln!(
                "flash install-cli: {} already exists (pass --force to replace)",
                dst.display()
            );
            return 1;
        }
        if let Err(err) = fs::copy(exe, &dst) {
            eprintln!("flash install-cli: cannot copy to {}: {err}", dst.display());
            return 1;
        }
        println!("Installed {} from {}", dst.display(), exe.display());
        return 0;
    }
    if let Some(found) = find_on_path("flash.exe") {
        println!(
            "flash.exe is already available on PATH at {}",
            found.display()
        );
    } else {
        println!(
            "On Windows, installing the Flash MSIX package registers `flash.exe` via App Execution Alias."
        );
        println!(
            "Check Settings > Apps > Advanced app settings > App execution aliases, or pass `--dir <folder>`."
        );
    }
    0
}

#[cfg(unix)]
fn dir_on_path(dir: &Path) -> bool {
    let target = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let Some(path_env) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_env).any(|entry| {
        let canon = fs::canonicalize(&entry).unwrap_or(entry);
        canon == target
    })
}
