//! Path-aware gate profile selection (`cargo xtask gate-scope`) for PR `just check` runs.
//!
//! Narrowing is strictly opt-in by allowlist and only applies on non-`main` branches when
//! `FLASH_FULL_GATE`, `FLASH_RELEASE_CHECK`, `FLASH_FORCE_UI`, and `FLASH_RUN_BENCH` are all
//! unset and `origin/main` can be diffed cleanly. Any unknown path, mixed-surface change,
//! build-file change, or git error falls back to [`GateProfile::Full`].

use std::collections::BTreeSet;
use std::path::Path;

use crate::{Paths, affected, git};

/// Which subset of `just check` gates needs to run for a branch diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateProfile {
    /// Every gate runs.
    Full,
    /// Only `plugins/` and/or `sdk/` changed.
    PluginsSdkOnly,
    /// Only `apps/mac/` changed.
    MacOnly,
    /// Only `apps/windows/` changed.
    WindowsOnly,
    /// Only `apps/linux/` changed.
    LinuxOnly,
}

impl GateProfile {
    /// Machine-readable token printed as the first word of `cargo xtask gate-scope`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::PluginsSdkOnly => "plugins-sdk",
            Self::MacOnly => "mac-only",
            Self::WindowsOnly => "windows-only",
            Self::LinuxOnly => "linux-only",
        }
    }
}

/// Decision returned by [`decide`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateDecision {
    /// Selected gate profile.
    pub profile: GateProfile,
    /// Short plain-English explanation printed beside the profile token.
    pub reason: String,
}

impl GateDecision {
    /// Single-line output read by `justfile`'s `_gate`.
    #[must_use]
    pub fn render(&self) -> String {
        format!("{} {}", self.profile.as_str(), self.reason)
    }
}

/// Environment override that forces [`GateProfile::Full`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceFullOverride {
    /// `FLASH_RELEASE_CHECK=1`
    ReleaseCheck,
    /// `FLASH_FULL_GATE=1`
    FullGate,
    /// `FLASH_FORCE_UI` non-empty (`1`, `os`, etc.)
    ForceUi,
    /// `FLASH_RUN_BENCH=1`
    RunBench,
}

impl ForceFullOverride {
    #[must_use]
    const fn reason(self) -> &'static str {
        match self {
            Self::ReleaseCheck => "FLASH_RELEASE_CHECK=1 forces the full gate",
            Self::FullGate => "FLASH_FULL_GATE=1 forces the full gate",
            Self::ForceUi => "FLASH_FORCE_UI is set, running full gate",
            Self::RunBench => "FLASH_RUN_BENCH=1 forces the full gate",
        }
    }
}

/// Pure inputs to [`decide`] so every edge case is unit-tested without spawning git.
#[derive(Debug)]
pub struct GateInputs<'a> {
    /// Active environment override forcing [`GateProfile::Full`], if any.
    pub force_full: Option<ForceFullOverride>,
    /// Current branch name (`None` on detached HEAD).
    pub branch: Option<&'a str>,
    /// Union of committed branch changes since `origin/main`, uncommitted edits, and untracked
    /// files, or a failure reason if git could not compute the diff against `origin/main`.
    pub changed: Result<&'a [String], &'a str>,
}

/// Classifies a single repository-relative path into an exclusive narrow surface, or `None` when
/// the path must force [`GateProfile::Full`].
#[must_use]
fn classify_narrow(path: &str) -> Option<GateProfile> {
    if path.starts_with("plugins/") || path.starts_with("sdk/") {
        Some(GateProfile::PluginsSdkOnly)
    } else if path.starts_with("apps/mac/") {
        Some(GateProfile::MacOnly)
    } else if path.starts_with("apps/windows/") {
        Some(GateProfile::WindowsOnly)
    } else if path.starts_with("apps/linux/") {
        Some(GateProfile::LinuxOnly)
    } else {
        None
    }
}

/// Chooses the narrowest provably safe [`GateProfile`] for `inputs`, falling back to
/// [`GateProfile::Full`] on any ambiguity or override flag.
#[must_use]
pub fn decide(inputs: &GateInputs<'_>) -> GateDecision {
    if let Some(override_reason) = inputs.force_full {
        return GateDecision {
            profile: GateProfile::Full,
            reason: override_reason.reason().to_owned(),
        };
    }
    match inputs.branch {
        None | Some("") => {
            return GateDecision {
                profile: GateProfile::Full,
                reason: "detached HEAD runs the full gate".to_owned(),
            };
        }
        Some("main") => {
            return GateDecision {
                profile: GateProfile::Full,
                reason: "branch main always runs the full gate".to_owned(),
            };
        }
        Some(_) => {}
    }

    let changed = match inputs.changed {
        Ok(paths) => paths,
        Err(err) => {
            return GateDecision {
                profile: GateProfile::Full,
                reason: format!("cannot diff against origin/main ({err})"),
            };
        }
    };

    if changed.is_empty() {
        return GateDecision {
            profile: GateProfile::Full,
            reason: "no branch diff against origin/main; running full gate".to_owned(),
        };
    }

    let mut chosen: Option<GateProfile> = None;
    for path in changed {
        let Some(kind) = classify_narrow(path) else {
            return GateDecision {
                profile: GateProfile::Full,
                reason: format!("shared path changed ({path})"),
            };
        };
        match chosen {
            None => chosen = Some(kind),
            Some(prev) if prev == kind => {}
            Some(prev) => {
                return GateDecision {
                    profile: GateProfile::Full,
                    reason: format!(
                        "multiple surfaces changed ({} and {})",
                        prev.as_str(),
                        kind.as_str()
                    ),
                };
            }
        }
    }

    let profile = chosen.unwrap_or(GateProfile::Full);
    let count = changed.len();
    GateDecision {
        profile,
        reason: format!(
            "all {count} changed file(s) stay inside {}",
            profile.as_str()
        ),
    }
}

/// Evaluates `cargo xtask gate-scope` against the live repository and environment variables and
/// prints `<profile> <reason>`.
pub(crate) fn print_gate_scope(paths: &Paths) {
    let force_full = if env_truthy("FLASH_RELEASE_CHECK") {
        Some(ForceFullOverride::ReleaseCheck)
    } else if env_truthy("FLASH_FULL_GATE") {
        Some(ForceFullOverride::FullGate)
    } else if std::env::var("FLASH_FORCE_UI").is_ok_and(|v| !v.is_empty()) {
        Some(ForceFullOverride::ForceUi)
    } else if env_truthy("FLASH_RUN_BENCH") {
        Some(ForceFullOverride::RunBench)
    } else {
        None
    };

    let branch = current_branch(&paths.root);
    let changed = collect_branch_changed(&paths.root);
    let changed_ref = match &changed {
        Ok(list) => Ok(list.as_slice()),
        Err(msg) => Err(msg.as_str()),
    };

    let decision = decide(&GateInputs {
        force_full,
        branch: branch.as_deref(),
        changed: changed_ref,
    });
    println!("{}", decision.render());
}

fn env_truthy(key: &str) -> bool {
    std::env::var(key).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn current_branch(root: &Path) -> Option<String> {
    let out = git(root, &["symbolic-ref", "--short", "-q", "HEAD"]).ok()?;
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn collect_branch_changed(root: &Path) -> Result<Vec<String>, String> {
    // Confirm origin/main exists and has a common ancestor with HEAD.
    let base = git(root, &["merge-base", "origin/main", "HEAD"])
        .map_err(|_| "origin/main merge-base unavailable".to_owned())?;
    let base = base.trim();
    if base.is_empty() {
        return Err("empty merge-base".to_owned());
    }

    let mut set = BTreeSet::new();
    let committed = git(
        root,
        &["diff", "--name-only", "--no-renames", "-z", base, "HEAD"],
    )
    .map_err(|_| "git diff base..HEAD failed".to_owned())?;
    for path in affected::split_nul(&committed) {
        set.insert(path.to_owned());
    }

    let working = git(root, &["diff", "--name-only", "--no-renames", "-z", "HEAD"])
        .map_err(|_| "git diff HEAD failed".to_owned())?;
    for path in affected::split_nul(&working) {
        set.insert(path.to_owned());
    }

    let untracked = git(
        root,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "--full-name",
            "-z",
        ],
    )
    .map_err(|_| "git ls-files failed".to_owned())?;
    for path in affected::split_nul(&untracked) {
        set.insert(path.to_owned());
    }

    Ok(set.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::{ForceFullOverride, GateInputs, GateProfile, decide};

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn pr_inputs(changed: &[String]) -> GateInputs<'_> {
        GateInputs {
            force_full: None,
            branch: Some("m/feature-test"),
            changed: Ok(changed),
        }
    }

    #[test]
    fn plugins_and_sdk_only_selects_plugins_sdk_profile() {
        let changed = strings(&[
            "plugins/onepassword/src/index.ts",
            "plugins/onepassword/manifest.json",
            "sdk/src/types.ts",
        ]);
        let d = decide(&pr_inputs(&changed));
        assert_eq!(d.profile, GateProfile::PluginsSdkOnly);
        assert!(d.render().starts_with("plugins-sdk "));
    }

    #[test]
    fn mac_only_selects_mac_profile() {
        let changed = strings(&[
            "apps/mac/Flash/Sources/FlashKit/Launcher/LauncherController.swift",
            "apps/mac/FlashCore/Sources/FlashCore/Core.swift",
        ]);
        let d = decide(&pr_inputs(&changed));
        assert_eq!(d.profile, GateProfile::MacOnly);
        assert!(d.render().starts_with("mac-only "));
    }

    #[test]
    fn windows_only_selects_windows_profile() {
        let changed = strings(&[
            "apps/windows/Flash.App/LauncherWindow.xaml.cs",
            "apps/windows/Flash.Kit.Tests/ActionsTests.cs",
        ]);
        let d = decide(&pr_inputs(&changed));
        assert_eq!(d.profile, GateProfile::WindowsOnly);
        assert!(d.render().starts_with("windows-only "));
    }

    #[test]
    fn linux_only_selects_linux_profile() {
        let changed = strings(&["apps/linux/src/main.rs", "apps/linux/Cargo.toml"]);
        let d = decide(&pr_inputs(&changed));
        assert_eq!(d.profile, GateProfile::LinuxOnly);
        assert!(d.render().starts_with("linux-only "));
    }

    #[test]
    fn mixed_surfaces_fall_back_to_full() {
        let changed = strings(&[
            "apps/mac/Flash/Sources/FlashKit/App/AppModel.swift",
            "apps/windows/Flash.Kit/Actions/ActionExecutor.cs",
        ]);
        let d = decide(&pr_inputs(&changed));
        assert_eq!(d.profile, GateProfile::Full);
        assert!(d.reason.contains("multiple surfaces"));
    }

    #[test]
    fn core_build_design_and_test_files_always_force_full() {
        for path in [
            "core/flash-core/src/lib.rs",
            "core/Cargo.toml",
            "core/Cargo.lock",
            "justfile",
            "design/tokens/dark.toml",
            "tests/scenarios/search.json",
            "DEVELOPMENT.md",
            "rust-toolchain.toml",
        ] {
            let changed = strings(&["apps/mac/Flash/Package.swift", path]);
            let d = decide(&pr_inputs(&changed));
            assert_eq!(d.profile, GateProfile::Full, "path {path} must force Full");
        }
    }

    #[test]
    fn env_overrides_and_main_branch_and_errors_always_force_full() {
        let changed = strings(&["plugins/uuid/src/index.ts"]);

        for override_kind in [
            ForceFullOverride::FullGate,
            ForceFullOverride::ReleaseCheck,
            ForceFullOverride::ForceUi,
            ForceFullOverride::RunBench,
        ] {
            let mut flag = pr_inputs(&changed);
            flag.force_full = Some(override_kind);
            assert_eq!(decide(&flag).profile, GateProfile::Full);
        }

        let mut on_main = pr_inputs(&changed);
        on_main.branch = Some("main");
        assert_eq!(decide(&on_main).profile, GateProfile::Full);

        let mut detached = pr_inputs(&changed);
        detached.branch = None;
        assert_eq!(decide(&detached).profile, GateProfile::Full);

        let empty = Vec::new();
        assert_eq!(decide(&pr_inputs(&empty)).profile, GateProfile::Full);

        let mut git_err = pr_inputs(&changed);
        git_err.changed = Err("origin/main missing");
        assert_eq!(decide(&git_err).profile, GateProfile::Full);
    }
}
