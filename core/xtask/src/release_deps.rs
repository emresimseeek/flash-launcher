//! `cargo xtask release-deps`: the crates flash-ffi ships stay free of the comparison matcher,
//! `toml`, the tracing subscriber crates and the test scratch crate, and `toml` serves only cbindgen
//! and xtask.
//!
//! The verdict reads cargo's standard output only. Cargo writes its status lines (a wait for the
//! build lock, say) to standard error, so a status line can never be read as a crate; standard
//! error is read only when cargo fails.

use std::fmt;

/// Crates that must not reach the release dependency tree of flash-ffi.
pub const FORBIDDEN: [&str; 6] = [
    "nucleo-matcher",
    "toml",
    "tracing-subscriber",
    "tracing-appender",
    "flash-testkit",
    "utoipa",
];

/// The only crates that may use `toml`.
pub const TOML_USERS: [&str; 2] = ["cbindgen", "xtask"];

/// What `cargo tree` printed when the workspace holds no `toml` at all.
const NO_SUCH_PACKAGE: &str = "did not match any packages";

/// The `cargo` arguments that list flash-ffi's release tree, one crate per line
/// (`name vX.Y.Z ...`).
pub const FFI_TREE_ARGS: [&str; 8] = [
    "tree",
    "--locked",
    "-p",
    "flash-ffi",
    "-e",
    "normal",
    "--prefix",
    "none",
];
/// The `cargo` arguments that list every user of `toml` in any kind of build, `toml` first.
pub const TOML_USERS_ARGS: [&str; 9] = [
    "tree",
    "--locked",
    "--workspace",
    "-e",
    "normal,dev,build",
    "-i",
    "toml",
    "--prefix",
    "none",
];

/// One finished `cargo tree` run.
pub struct Run<'a> {
    pub is_success: bool,
    pub stdout: &'a str,
    pub stderr: &'a str,
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The release tree of flash-ffi could not be listed.
    TreeUnlisted(String),
    /// A forbidden crate is in the release tree of flash-ffi.
    Shipped(&'static str),
    /// The users of `toml` could not be listed (two versions, say).
    TomlUsersUnlisted(String),
    /// Crates other than cbindgen and xtask use `toml`.
    OtherTomlUsers(Vec<String>),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::TreeUnlisted(stderr) => {
                write!(
                    f,
                    "cannot list the release dependency tree of flash-ffi: {stderr}"
                )
            }
            Problem::Shipped(name) => {
                write!(f, "{name} is in the release dependency tree of flash-ffi")
            }
            Problem::TomlUsersUnlisted(stderr) => {
                write!(f, "cannot list the users of toml: {stderr}")
            }
            Problem::OtherTomlUsers(names) => write!(
                f,
                "toml is used by more than cbindgen and xtask: {}",
                names.join(" ")
            ),
        }
    }
}

/// The line a passing check prints.
pub const OK_LINE: &str = "release dependencies ok: no nucleo-matcher, toml, tracing-subscriber, tracing-appender or flash-testkit in flash-ffi; toml only under cbindgen and xtask";

/// The broken rules, given flash-ffi's release tree and the inverse tree of `toml`.
pub fn check(ffi_tree: &Run<'_>, toml_users: &Run<'_>) -> Vec<Problem> {
    let mut problems = Vec::new();
    if ffi_tree.is_success {
        problems.extend(
            FORBIDDEN
                .into_iter()
                .filter(|name| crate_names(ffi_tree.stdout).any(|line| line == *name))
                .map(Problem::Shipped),
        );
    } else {
        problems.push(Problem::TreeUnlisted(ffi_tree.stderr.trim().to_owned()));
    }
    match other_toml_users(toml_users) {
        Ok(others) if others.is_empty() => {}
        Ok(others) => problems.push(Problem::OtherTomlUsers(others)),
        Err(problem) => problems.push(problem),
    }
    problems
}

/// The users of `toml` other than cbindgen and xtask, sorted and each once; none when the
/// workspace holds no `toml`.
fn other_toml_users(run: &Run<'_>) -> Result<Vec<String>, Problem> {
    if !run.is_success {
        if run.stderr.contains(NO_SUCH_PACKAGE) {
            return Ok(Vec::new());
        }
        return Err(Problem::TomlUsersUnlisted(run.stderr.trim().to_owned()));
    }
    // The inverse tree starts with `toml` itself; every later line is a crate that uses it.
    let mut others: Vec<String> = crate_names(run.stdout)
        .skip(1)
        .filter(|name| !TOML_USERS.contains(name))
        .map(str::to_owned)
        .collect();
    others.sort();
    others.dedup();
    Ok(others)
}

/// The crate name that starts each non-blank line of a flat `cargo tree` listing.
fn crate_names(listing: &str) -> impl Iterator<Item = &str> {
    listing
        .lines()
        .filter_map(|line| line.split_whitespace().next())
}

#[cfg(test)]
mod tests {
    use super::{Problem, Run, check};

    const FFI_TREE: &str = "flash-ffi v0.1.0 (/repo/core/flash-ffi)\nflash-core v0.1.0 (/repo/core/flash-core)\narc-swap v1.9.5\n";
    const TOML_TREE: &str = "toml v0.9.12+spec-1.1.0\ncbindgen v0.29.4\nxtask v0.1.0 (/repo/core/xtask)\nxtask v0.1.0 (/repo/core/xtask)\n";
    const BLOCKING: &str = "    Blocking waiting for file lock on package cache\n";

    fn ok(stdout: &str) -> Run<'_> {
        Run {
            is_success: true,
            stdout,
            stderr: "",
        }
    }

    fn failed(stderr: &str) -> Run<'_> {
        Run {
            is_success: false,
            stdout: "",
            stderr,
        }
    }

    #[test]
    fn a_clean_tree_passes() {
        assert_eq!(check(&ok(FFI_TREE), &ok(TOML_TREE)), Vec::new());
    }

    // Cargo prints its lock wait on standard error while another cargo holds the lock.
    #[test]
    fn a_lock_wait_on_standard_error_is_not_a_crate() {
        let users = Run {
            is_success: true,
            stdout: TOML_TREE,
            stderr: BLOCKING,
        };
        let tree = Run {
            is_success: true,
            stdout: FFI_TREE,
            stderr: BLOCKING,
        };
        assert_eq!(check(&tree, &users), Vec::new());
    }

    #[test]
    fn a_third_toml_user_fails_naming_it() {
        let users = format!("{TOML_TREE}flash-core v0.1.0 (/repo/core/flash-core)\n");
        assert_eq!(
            check(&ok(FFI_TREE), &ok(&users)),
            vec![Problem::OtherTomlUsers(vec!["flash-core".to_owned()])]
        );
        assert_eq!(
            Problem::OtherTomlUsers(vec!["flash-core".to_owned(), "flash-ffi".to_owned()])
                .to_string(),
            "toml is used by more than cbindgen and xtask: flash-core flash-ffi"
        );
    }

    #[test]
    fn a_workspace_without_toml_has_no_users() {
        let users = failed("error: package ID specification `toml` did not match any packages\n");
        assert_eq!(check(&ok(FFI_TREE), &users), Vec::new());
    }

    #[test]
    fn any_other_failure_to_list_the_users_fails_showing_its_error() {
        let users = failed("error: There are multiple `toml` packages in your project\n");
        let problems = check(&ok(FFI_TREE), &users);
        assert_eq!(
            problems,
            vec![Problem::TomlUsersUnlisted(
                "error: There are multiple `toml` packages in your project".to_owned()
            )]
        );
        assert_eq!(
            problems[0].to_string(),
            "cannot list the users of toml: error: There are multiple `toml` packages in your project"
        );
    }

    #[test]
    fn a_failure_to_list_the_release_tree_fails_showing_its_error() {
        let tree = failed("error: no package flash-ffi\n");
        let problems = check(&tree, &ok(TOML_TREE));
        assert_eq!(
            problems,
            vec![Problem::TreeUnlisted(
                "error: no package flash-ffi".to_owned()
            )]
        );
        assert_eq!(
            problems[0].to_string(),
            "cannot list the release dependency tree of flash-ffi: error: no package flash-ffi"
        );
    }

    #[test]
    fn each_forbidden_crate_in_the_release_tree_fails_naming_it() {
        for name in [
            "nucleo-matcher",
            "toml",
            "tracing-subscriber",
            "tracing-appender",
            "flash-testkit",
            "utoipa",
        ] {
            let tree = format!("{FFI_TREE}{name} v1.0.0\n");
            let problems = check(&ok(&tree), &ok(TOML_TREE));
            assert_eq!(problems, vec![Problem::Shipped(name)], "{name}");
            assert_eq!(
                problems[0].to_string(),
                format!("{name} is in the release dependency tree of flash-ffi")
            );
        }
    }

    // `grep "^toml "` in the old recipe matched the name and a space, never a longer name.
    #[test]
    fn a_crate_whose_name_starts_with_a_forbidden_one_passes() {
        let tree = format!("{FFI_TREE}toml_edit v0.25.20\ntoml_datetime v0.7.0\n");
        assert_eq!(check(&ok(&tree), &ok(TOML_TREE)), Vec::new());
    }
}
