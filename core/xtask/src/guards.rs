//! Codebase safety and size guards enforced by `cargo xtask guards`:
//!
//! 1. `#![forbid(unsafe_code)]` crate allowlist across all `core/` and `apps/linux/` crates.
//! 2. 1,000-line cap on non-test, non-generated source files across Rust (`core/` and `apps/linux/`),
//!    C# (`apps/windows/Flash.{App,Kit,Core}/`), and Swift (`apps/mac/Flash/Sources/`).

use std::path::{Path, PathBuf};

use crate::TaskError;

/// Maximum allowed line count for any non-test, non-generated source file.
pub const MAX_SOURCE_LINES: usize = 1000;

/// Workspace crates permitted to omit `#![forbid(unsafe_code)]`.
///
/// Each entry records `(crate_dir_name, requires_deny_attr, justification)`.
/// Every other crate under `core/` must declare `#![forbid(unsafe_code)]` in its crate root(s).
pub const UNSAFE_CRATE_ALLOWLIST: &[(&str, bool, &str)] = &[
    (
        "flash-box",
        true,
        "loads core-verified Wasmtime .cwasm artifacts (denies unsafe_code everywhere except code.rs)",
    ),
    (
        "flash-ffi",
        false,
        "C ABI extern exports and raw pointer marshaling",
    ),
    (
        "flash-index",
        false,
        "memory-mapped index reader and OS metadata syscalls",
    ),
    (
        "flash-plugin-host",
        true,
        "POSIX process groups and Win32 Job Object FFI in os/ (denies unsafe_code elsewhere)",
    ),
    (
        "flash-shell",
        true,
        "Win32 shell FFI in taskbar.rs and watchdog.rs (denies unsafe_code elsewhere)",
    ),
];

const WINDOWS_SOURCE_ROOTS: &[&str] = &[
    "apps/windows/Flash.App",
    "apps/windows/Flash.Kit",
    "apps/windows/Flash.Core",
];

const MAC_SOURCE_ROOT: &str = "apps/mac/Flash/Sources";

const LINUX_SOURCE_ROOT: &str = "apps/linux";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub crates_checked: usize,
    pub files_checked: usize,
}

/// Runs both the `#![forbid(unsafe_code)]` crate allowlist check and the 1,000-line source cap.
pub fn check(root: &Path) -> Result<Summary, TaskError> {
    let mut violations = Vec::new();
    let crates_checked = check_unsafe_allowlist(root, &mut violations)?;
    let files_checked = check_source_line_cap(root, &mut violations)?;

    if violations.is_empty() {
        Ok(Summary {
            crates_checked,
            files_checked,
        })
    } else {
        Err(TaskError::CheckFailed(format!(
            "guards failed ({} violation{}):\n  {}",
            violations.len(),
            if violations.len() == 1 { "" } else { "s" },
            violations.join("\n  ")
        )))
    }
}

fn check_unsafe_allowlist(root: &Path, violations: &mut Vec<String>) -> Result<usize, TaskError> {
    let core_dir = root.join("core");
    let crates = workspace_crate_dirs(&core_dir)?;

    for &(allowed, _, _) in UNSAFE_CRATE_ALLOWLIST {
        if !crates.iter().any(|(name, _)| name == allowed) {
            violations.push(format!(
                "stale UNSAFE_CRATE_ALLOWLIST entry: core/{allowed} does not exist"
            ));
        }
    }

    for (name, crate_dir) in &crates {
        let src_dir = crate_dir.join("src");
        let roots: Vec<PathBuf> = ["lib.rs", "main.rs"]
            .into_iter()
            .map(|file| src_dir.join(file))
            .filter(|path| path.is_file())
            .collect();

        if roots.is_empty() {
            violations.push(format!(
                "core/{name}/src has neither lib.rs nor main.rs; cannot verify unsafe_code policy"
            ));
            continue;
        }

        let allow = UNSAFE_CRATE_ALLOWLIST
            .iter()
            .find(|(allowed, _, _)| allowed == name);

        match allow {
            None => {
                for entry in roots {
                    let text = read_text(&entry)?;
                    if !has_crate_attr(&text, "#![forbid(unsafe_code)]") {
                        violations.push(format!(
                            "{}: missing #![forbid(unsafe_code)] (not in UNSAFE_CRATE_ALLOWLIST)",
                            rel(root, &entry)
                        ));
                    }
                }
            }
            Some(&(_, true, _)) => {
                for entry in roots {
                    let text = read_text(&entry)?;
                    if !has_crate_attr(&text, "#![deny(unsafe_code)]")
                        && !has_crate_attr(&text, "#![forbid(unsafe_code)]")
                    {
                        violations.push(format!(
                            "{}: allowlisted crate must still declare #![deny(unsafe_code)]",
                            rel(root, &entry)
                        ));
                    }
                }
            }
            Some(&(_, false, _)) => {}
        }
    }

    let mut checked = crates.len();
    let linux_dir = root.join(LINUX_SOURCE_ROOT);
    let linux_crates = rust_crate_dirs(&linux_dir)?;
    for (name, crate_dir) in &linux_crates {
        let src_dir = crate_dir.join("src");
        let roots: Vec<PathBuf> = ["lib.rs", "main.rs"]
            .into_iter()
            .map(|file| src_dir.join(file))
            .filter(|path| path.is_file())
            .collect();
        if roots.is_empty() {
            violations.push(format!(
                "{}/src has neither lib.rs nor main.rs; cannot verify unsafe_code policy",
                rel(root, crate_dir)
            ));
            continue;
        }
        for entry in roots {
            let text = read_text(&entry)?;
            if !has_crate_attr(&text, "#![forbid(unsafe_code)]") {
                violations.push(format!(
                    "{}: missing #![forbid(unsafe_code)] (apps/linux crate {name})",
                    rel(root, &entry)
                ));
            }
        }
    }
    checked += linux_crates.len();

    Ok(checked)
}

fn check_source_line_cap(root: &Path, violations: &mut Vec<String>) -> Result<usize, TaskError> {
    let mut files_checked = 0usize;

    // 1. Rust: core/*/src/**/*.rs (excluding tests, benches, and test helper modules)
    let core_dir = root.join("core");
    for (_, crate_dir) in workspace_crate_dirs(&core_dir)? {
        let src_dir = crate_dir.join("src");
        for file in collect_files(&src_dir, "rs", &is_skipped_rust_dir)? {
            if is_rust_test_file(&file) {
                continue;
            }
            files_checked += 1;
            check_line_count(root, &file, violations)?;
        }
    }

    // 2. C#: apps/windows/Flash.{App,Kit,Core}/**/*.cs (excluding obj/, bin/, and *.g.cs)
    for rel_dir in WINDOWS_SOURCE_ROOTS {
        let dir = root.join(rel_dir);
        if !dir.is_dir() {
            continue;
        }
        for file in collect_files(&dir, "cs", &is_skipped_csharp_dir)? {
            if is_generated_csharp_file(&file) {
                continue;
            }
            files_checked += 1;
            check_line_count(root, &file, violations)?;
        }
    }

    // 3. Swift: apps/mac/Flash/Sources/**/*.swift (excluding generated FlashTokens.swift)
    let mac_dir = root.join(MAC_SOURCE_ROOT);
    if mac_dir.is_dir() {
        for file in collect_files(&mac_dir, "swift", &|_| false)? {
            if is_generated_swift_file(&file) {
                continue;
            }
            files_checked += 1;
            check_line_count(root, &file, violations)?;
        }
    }

    // 4. Rust (Linux): apps/linux/**/src/**/*.rs (excluding target/, tests/, benches/, and generated flash_tokens.rs)
    let linux_dir = root.join(LINUX_SOURCE_ROOT);
    for (_, crate_dir) in rust_crate_dirs(&linux_dir)? {
        let src_dir = crate_dir.join("src");
        for file in collect_files(&src_dir, "rs", &is_skipped_rust_dir)? {
            if is_rust_test_file(&file) || is_generated_rust_file(&file) {
                continue;
            }
            files_checked += 1;
            check_line_count(root, &file, violations)?;
        }
    }

    Ok(files_checked)
}

fn check_line_count(
    root: &Path,
    path: &Path,
    violations: &mut Vec<String>,
) -> Result<(), TaskError> {
    let text = read_text(path)?;
    let lines = text.lines().count();
    if lines > MAX_SOURCE_LINES {
        violations.push(format!(
            "{}: {lines} lines exceeds the {MAX_SOURCE_LINES}-line non-test source cap",
            rel(root, path)
        ));
    }
    Ok(())
}

fn workspace_crate_dirs(core_dir: &Path) -> Result<Vec<(String, PathBuf)>, TaskError> {
    if !core_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut crates = Vec::new();
    let entries = std::fs::read_dir(core_dir).map_err(|source| TaskError::Io {
        path: core_dir.to_owned(),
        source,
    })?;
    for entry in entries {
        let path = entry
            .map_err(|source| TaskError::Io {
                path: core_dir.to_owned(),
                source,
            })?
            .path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == "target" {
            continue;
        }
        if path.join("Cargo.toml").is_file() && path.join("src").is_dir() {
            crates.push((name.to_owned(), path));
        }
    }
    crates.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(crates)
}

fn collect_files(
    dir: &Path,
    extension: &str,
    skip_dir: &dyn Fn(&str) -> bool,
) -> Result<Vec<PathBuf>, TaskError> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(next) = stack.pop() {
        let entries = std::fs::read_dir(&next).map_err(|source| TaskError::Io {
            path: next.clone(),
            source,
        })?;
        for entry in entries {
            let path = entry
                .map_err(|source| TaskError::Io {
                    path: next.clone(),
                    source,
                })?
                .path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && skip_dir(name)
                {
                    continue;
                }
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == extension) {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn is_skipped_rust_dir(name: &str) -> bool {
    matches!(name, "tests" | "benches")
}

fn is_rust_test_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name == "tests.rs"
        || name == "test_support.rs"
        || name == "dev_tests.rs"
        || name.ends_with("_tests.rs")
}

fn is_skipped_csharp_dir(name: &str) -> bool {
    matches!(name, "obj" | "bin")
}

fn is_generated_csharp_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.ends_with(".g.cs"))
}

fn rust_crate_dirs(root_dir: &Path) -> Result<Vec<(String, PathBuf)>, TaskError> {
    if !root_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut crates = Vec::new();
    if root_dir.join("Cargo.toml").is_file() && root_dir.join("src").is_dir() {
        let name = root_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("linux")
            .to_owned();
        crates.push((name, root_dir.to_owned()));
    }
    crates.extend(workspace_crate_dirs(root_dir)?);
    crates.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(crates)
}

fn is_generated_rust_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == "flash_tokens.rs")
}

fn is_generated_swift_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == "FlashTokens.swift")
}

fn has_crate_attr(text: &str, attr: &str) -> bool {
    text.lines().any(|line| line.trim() == attr)
}

fn read_text(path: &Path) -> Result<String, TaskError> {
    std::fs::read_to_string(path).map_err(|source| TaskError::Io {
        path: path.to_owned(),
        source,
    })
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(root: &Path, rel_path: &str, content: &str) {
        let path = root.join(rel_path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn seed_allowlisted_crates(root: &Path) {
        for &(name, needs_deny, _) in UNSAFE_CRATE_ALLOWLIST {
            write_file(root, &format!("core/{name}/Cargo.toml"), "[package]\n");
            let body = if needs_deny {
                "#![deny(unsafe_code)]\n"
            } else {
                "// allowlisted unsafe crate\n"
            };
            write_file(root, &format!("core/{name}/src/lib.rs"), body);
        }
    }

    #[test]
    fn repo_passes_guards() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let summary = check(root).expect("repository must pass xtask guards");
        assert!(summary.crates_checked >= 17);
        assert!(summary.files_checked > 100);
    }

    #[test]
    fn missing_forbid_unsafe_in_non_allowlisted_crate_fails() {
        let scratch = flash_testkit::Scratch::new("xtask-guards", "forbid");
        seed_allowlisted_crates(scratch.path());
        write_file(scratch.path(), "core/flash-new/Cargo.toml", "[package]\n");
        write_file(
            scratch.path(),
            "core/flash-new/src/lib.rs",
            "pub fn ok() {}\n",
        );

        let err = check(scratch.path()).unwrap_err().to_string();
        assert!(
            err.contains("core/flash-new/src/lib.rs: missing #![forbid(unsafe_code)]"),
            "{err}"
        );
    }

    #[test]
    fn deny_allowlisted_crate_without_deny_attr_fails() {
        let scratch = flash_testkit::Scratch::new("xtask-guards", "deny");
        seed_allowlisted_crates(scratch.path());
        write_file(
            scratch.path(),
            "core/flash-box/src/lib.rs",
            "pub fn ok() {}\n",
        );

        let err = check(scratch.path()).unwrap_err().to_string();
        assert!(
            err.contains("core/flash-box/src/lib.rs: allowlisted crate must still declare #![deny(unsafe_code)]"),
            "{err}"
        );
    }

    #[test]
    fn oversized_non_test_sources_fail_while_tests_and_generated_pass() {
        let scratch = flash_testkit::Scratch::new("xtask-guards", "lines");
        seed_allowlisted_crates(scratch.path());

        let exact_1000 = "fn x() {}\n".repeat(1000);
        let over_1001 = "fn x() {}\n".repeat(1001);
        let huge_1200 = "// line\n".repeat(1200);

        // Exactly 1,000 lines passes across Rust and Swift.
        write_file(scratch.path(), "core/flash-ok/Cargo.toml", "[package]\n");
        write_file(
            scratch.path(),
            "core/flash-ok/src/lib.rs",
            &format!("#![forbid(unsafe_code)]\n{}", "fn ok() {}\n".repeat(999)),
        );
        write_file(
            scratch.path(),
            "apps/mac/Flash/Sources/FlashKit/App/AppDelegate.swift",
            &exact_1000,
        );
        // Test files and generated files over 1,000 lines pass.
        write_file(scratch.path(), "core/flash-ok/src/big_tests.rs", &huge_1200);
        write_file(scratch.path(), "core/flash-ok/src/tests/big.rs", &huge_1200);
        write_file(
            scratch.path(),
            "apps/windows/Flash.Core/Native/NativeMethods.g.cs",
            &huge_1200,
        );
        write_file(
            scratch.path(),
            "apps/mac/Flash/Sources/FlashKit/Design/FlashTokens.swift",
            &huge_1200,
        );

        let ok = check(scratch.path()).expect("boundary, test, and generated files pass");
        assert!(ok.files_checked >= 2);

        // Non-test sources at 1,001 lines fail across Rust, C#, and Swift (no Swift exceptions).
        write_file(scratch.path(), "core/flash-ok/src/big.rs", &over_1001);
        write_file(scratch.path(), "apps/windows/Flash.Kit/Big.cs", &over_1001);
        write_file(
            scratch.path(),
            "apps/mac/Flash/Sources/FlashKit/Design/Theme.swift",
            &over_1001,
        );

        let err = check(scratch.path()).unwrap_err().to_string();
        assert!(
            err.contains("core/flash-ok/src/big.rs: 1001 lines"),
            "{err}"
        );
        assert!(
            err.contains("apps/windows/Flash.Kit/Big.cs: 1001 lines"),
            "{err}"
        );
        assert!(
            err.contains("apps/mac/Flash/Sources/FlashKit/Design/Theme.swift: 1001 lines"),
            "{err}"
        );
    }
}
