//! The scope of `just fast`: which workspace crates the uncommitted changes touch. The fast loop
//! lints those crates and tests them plus everything that depends on them; `just check` stays the
//! unfiltered gate.

use std::collections::BTreeSet;

use crate::TaskError;

/// A workspace member and the directory that holds it, relative to the repository root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub dir: String,
}

/// What the fast loop has to cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Nothing Rust can see changed.
    None,
    /// These crates changed; their dependents are found by nextest's `rdeps`.
    Crates(BTreeSet<String>),
    /// The change can reach every crate; the string names the path that decided it.
    Workspace(String),
}

impl Scope {
    /// One line for the recipe: `none`, `all` or the crate names separated by spaces.
    pub fn render(&self) -> String {
        match self {
            Scope::None => "none".to_owned(),
            Scope::Workspace(_) => "all".to_owned(),
            Scope::Crates(names) => names
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

/// Files and folders that change the build, the toolchain or the recipes themselves, so a change
/// in one of them can move every crate (feature unification, lint config, test runner config).
const WHOLE_WORKSPACE_FILES: &[&str] = &[
    "core/Cargo.toml",
    "core/Cargo.lock",
    "rust-toolchain.toml",
    "justfile",
];
const WHOLE_WORKSPACE_DIRS: &[&str] = &["core/.cargo/", "core/xtask/"];

/// Paths no Rust build or test reads. Everything else that is not inside a member counts as the
/// whole workspace, so a new kind of file is covered until someone lists it here on purpose.
/// `tests/` is not here: the search quality sets and the budgets live there and Rust reads them.
/// `design/` is read by `cargo xtask tokens` alone, which `just fast` runs on every pass.
const NO_RUST_DIRS: &[&str] = &["apps/", ".github/", ".githooks/", "design/", "plugins/"];

/// Folders outside `core/` that Rust tests read: the host embeds the SDK's runner and runs its
/// fixture plugins, and the protocol tests decode the committed fixtures.
const READ_BY_CRATES: &[(&str, &str)] = &[
    ("sdk/", "flash-plugin-host"),
    ("sdk/schema/", "flash-plugin-protocol"),
    ("sdk/box/", "flash-cli"),
];
const NO_RUST_FILES: &[&str] = &[
    ".editorconfig",
    ".gitignore",
    ".swift-format",
    "cliff.toml",
    "deny.toml",
];

/// Decides the scope for `changed`, repository-relative paths with `/` separators.
pub fn scope(changed: &[&str], members: &[Member]) -> Scope {
    let mut crates = BTreeSet::new();
    for &path in changed {
        if WHOLE_WORKSPACE_FILES.contains(&path)
            || WHOLE_WORKSPACE_DIRS.iter().any(|dir| path.starts_with(dir))
        {
            return Scope::Workspace(path.to_owned());
        }
        if let Some(member) = members.iter().find(|m| is_inside(path, &m.dir)) {
            crates.insert(member.name.clone());
            continue;
        }
        let readers: Vec<&str> = READ_BY_CRATES
            .iter()
            .filter(|(dir, _)| path.starts_with(dir))
            .map(|(_, name)| *name)
            .collect();
        if !readers.is_empty() {
            crates.extend(readers.into_iter().map(str::to_owned));
            continue;
        }
        if is_without_rust(path) {
            continue;
        }
        return Scope::Workspace(path.to_owned());
    }
    if crates.is_empty() {
        Scope::None
    } else {
        Scope::Crates(crates)
    }
}

fn is_inside(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Top-level Markdown only: a `.md` inside a crate can be pulled in with `include_str!`.
fn is_without_rust(path: &str) -> bool {
    NO_RUST_DIRS.iter().any(|dir| path.starts_with(dir))
        || NO_RUST_FILES.contains(&path)
        || (!path.contains('/')
            && std::path::Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md")))
}

/// Paths whose change means the SDK checks run: `tsc`, the runner tests and the protocol file check.
const SDK_PATHS: &[&str] = &[
    "sdk/",
    "plugins/",
    "core/flash-plugin-protocol/",
    "core/flash-plugin-host/tests/fixtures/",
    "core/xtask/src/protocol.rs",
];

/// Whether `just fast` runs the SDK checks for `changed`.
pub fn sdk_scope<S: AsRef<str>>(changed: &[S]) -> bool {
    changed
        .iter()
        .any(|path| SDK_PATHS.iter().any(|p| path.as_ref().starts_with(p)))
}

/// Which test suites of one app `just fast` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AppScope {
    /// No file of the app changed.
    None,
    /// The app, its logic or the files it links changed: the app's logic tests run.
    App,
    /// The core wrapper or the build files it shares changed: its tests run, and the app's too,
    /// since the app depends on it.
    Wrapper,
}

impl AppScope {
    /// One word for the recipe: `none`, `app` or `wrapper`.
    pub fn render(self) -> &'static str {
        match self {
            AppScope::None => "none",
            AppScope::App => "app",
            AppScope::Wrapper => "wrapper",
        }
    }
}

const MAC_APP_PATHS: &[&str] = &["apps/mac/Flash/"];
const MAC_WRAPPER_PATHS: &[&str] = &["apps/mac/FlashCore/"];
const LINUX_APP_PATHS: &[&str] = &["apps/linux/"];

// The app links the generated token files and the icon copies, so design changes reach it too.
const WINDOWS_APP_PATHS: &[&str] = &[
    "apps/windows/Flash.Kit/",
    "apps/windows/Flash.App/",
    "apps/windows/Flash.Kit.Tests/",
    "apps/windows/Flash.UiTests/",
    "apps/windows/Flash.App.slnx",
    "design/generated/",
    "design/icon/",
];
const WINDOWS_WRAPPER_PATHS: &[&str] = &[
    "apps/windows/Flash.Core/",
    "apps/windows/Flash.Bridge.Tests/",
    "apps/windows/Directory.Build.props",
    "apps/windows/Directory.Packages.props",
    "apps/windows/global.json",
];

/// The widest scope any path of `changed` falls in, given the app's wrapper and app prefixes.
pub fn app_scope(changed: &[&str], wrapper_paths: &[&str], app_paths: &[&str]) -> AppScope {
    changed
        .iter()
        .map(|path| {
            if wrapper_paths.iter().any(|p| path.starts_with(p)) {
                AppScope::Wrapper
            } else if app_paths.iter().any(|p| path.starts_with(p)) {
                AppScope::App
            } else {
                AppScope::None
            }
        })
        .max()
        .unwrap_or(AppScope::None)
}

/// The Mac scope of `changed`: which Swift packages' tests run.
pub fn mac_scope(changed: &[&str]) -> AppScope {
    app_scope(changed, MAC_WRAPPER_PATHS, MAC_APP_PATHS)
}

/// The Windows scope of `changed`: which C# test projects run.
pub fn windows_scope(changed: &[&str]) -> AppScope {
    app_scope(changed, WINDOWS_WRAPPER_PATHS, WINDOWS_APP_PATHS)
}

/// The Linux scope of `changed`: whether the GTK4 Linux app changed.
pub fn linux_scope(changed: &[&str]) -> AppScope {
    app_scope(changed, &[], LINUX_APP_PATHS)
}

/// The folder of the workspace, relative to the repository root.
const CORE_DIR: &str = "core";

/// Reads the members from the workspace manifest and each member's own package name.
pub fn members(
    workspace_manifest: &str,
    member_manifest: impl Fn(&str) -> Result<String, TaskError>,
) -> Result<Vec<Member>, TaskError> {
    let config = |message: String| TaskError::Config(message);
    let table: toml::Table = workspace_manifest
        .parse()
        .map_err(|e| config(format!("{CORE_DIR}/Cargo.toml: {e}")))?;
    let Some(list) = table
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
    else {
        return Err(config(format!(
            "{CORE_DIR}/Cargo.toml: no [workspace] members"
        )));
    };
    list.iter()
        .map(|entry| {
            let dir = entry.as_str().ok_or_else(|| {
                config(format!(
                    "{CORE_DIR}/Cargo.toml: every workspace member must be a string"
                ))
            })?;
            // A glob member would need its own expansion; failing keeps the mapper honest.
            if dir.contains(['*', '?', '[']) || dir.contains("..") {
                return Err(config(format!(
                    "{CORE_DIR}/Cargo.toml: member {dir} is not a plain folder"
                )));
            }
            let manifest: toml::Table = member_manifest(dir)?
                .parse()
                .map_err(|e| config(format!("{CORE_DIR}/{dir}/Cargo.toml: {e}")))?;
            let name = manifest
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
                .ok_or_else(|| config(format!("{CORE_DIR}/{dir}/Cargo.toml: no package name")))?;
            Ok(Member {
                name: name.to_owned(),
                dir: format!("{CORE_DIR}/{}", dir.trim_end_matches('/')),
            })
        })
        .collect()
}

/// Splits `git ... -z` output into paths.
pub fn split_nul(output: &str) -> impl Iterator<Item = &str> {
    output.split('\0').filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        AppScope, Member, Scope, linux_scope, mac_scope, members, scope, sdk_scope, split_nul,
        windows_scope,
    };
    use crate::TaskError;

    fn workspace() -> Vec<Member> {
        [
            "flash-search",
            "flash-store",
            "flash-index",
            "flash-core",
            "flash-ffi",
            "xtask",
        ]
        .iter()
        .map(|name| Member {
            name: (*name).to_owned(),
            dir: format!("core/{name}"),
        })
        .collect()
    }

    fn crates(names: &[&str]) -> Scope {
        Scope::Crates(
            names
                .iter()
                .map(|n| (*n).to_owned())
                .collect::<BTreeSet<_>>(),
        )
    }

    #[test]
    fn a_file_inside_a_crate_selects_that_crate() {
        let changed = ["core/flash-store/src/lib.rs"];
        assert_eq!(scope(&changed, &workspace()), crates(&["flash-store"]));
    }

    #[test]
    fn files_in_two_crates_select_both_once() {
        let changed = [
            "core/flash-search/src/lib.rs",
            "core/flash-core/benches/keystroke.rs",
            "core/flash-search/tests/quality.rs",
        ];
        assert_eq!(
            scope(&changed, &workspace()),
            crates(&["flash-core", "flash-search"])
        );
    }

    #[test]
    fn build_and_recipe_files_mean_the_whole_workspace() {
        for path in [
            "core/Cargo.toml",
            "core/Cargo.lock",
            "rust-toolchain.toml",
            "justfile",
            "core/.cargo/config.toml",
            "core/xtask/src/main.rs",
        ] {
            let changed = ["core/flash-store/src/lib.rs", path];
            assert_eq!(
                scope(&changed, &workspace()),
                Scope::Workspace(path.to_owned()),
                "{path}"
            );
        }
    }

    #[test]
    fn an_unknown_path_means_the_whole_workspace() {
        for path in [
            "core/.config/nextest.toml",
            "core/clippy.toml",
            "core/cbindgen.toml",
            "tests/search/cases-v1.toml",
            "tests/budgets/budgets.toml",
            "notes/todo.md",
            "core/flash-core-extra/src/lib.rs",
            "core/flash-core",
        ] {
            assert_eq!(
                scope(&[path], &workspace()),
                Scope::Workspace(path.to_owned()),
                "{path}"
            );
        }
    }

    #[test]
    fn app_and_repo_files_need_no_rust_run() {
        let changed = [
            "apps/mac/FlashCore/Sources/Flash/Core.swift",
            "apps/windows/Flash.Core/Native/NativeMethods.g.cs",
            "README.md",
            "DEVELOPMENT.md",
            ".githooks/pre-push",
            ".github/dependabot.yml",
            "deny.toml",
            ".gitignore",
            "design/tokens/theme.dark.tokens.json",
            "design/generated/FlashTokens.xaml",
        ];
        assert_eq!(scope(&changed, &workspace()), Scope::None);
        assert_eq!(scope(&[], &workspace()), Scope::None);
    }

    #[test]
    fn mac_scope_app_files() {
        let changed = [
            "apps/mac/Flash/Sources/FlashKit/Launcher/SearchSession.swift",
            "apps/mac/Flash/Package.swift",
        ];
        assert_eq!(mac_scope(&changed), AppScope::App);
    }

    #[test]
    fn mac_scope_wrapper_files_include_app() {
        let changed = [
            "apps/mac/Flash/Sources/Flash/FlashApp.swift",
            "apps/mac/FlashCore/Sources/FlashCore/Core.swift",
        ];
        assert_eq!(mac_scope(&changed), AppScope::Wrapper);
        assert_eq!(
            mac_scope(&["apps/mac/FlashCore/Package.swift"]),
            AppScope::Wrapper
        );
    }

    #[test]
    fn mac_scope_ignores_other_paths() {
        let changed = [
            "core/flash-core/src/lib.rs",
            "README.md",
            "apps/mac/README.md",
            "apps/mac/FlashExtra/x.swift",
            "apps/mac/Flash",
        ];
        assert_eq!(mac_scope(&changed), AppScope::None);
        assert_eq!(mac_scope(&[]), AppScope::None);
    }

    #[test]
    fn windows_scope_app_files() {
        let changed = [
            "apps/windows/Flash.Kit/HotKey/Combo.cs",
            "apps/windows/Flash.App/LauncherWindow.xaml",
            "apps/windows/Flash.Kit.Tests/ComboTests.cs",
            "apps/windows/Flash.UiTests/KeySender.cs",
            "apps/windows/Flash.App.slnx",
        ];
        assert_eq!(windows_scope(&changed), AppScope::App);
    }

    #[test]
    fn windows_scope_wrapper_files_include_app() {
        let changed = [
            "apps/windows/Flash.Kit/HotKey/Combo.cs",
            "apps/windows/Flash.Core/Log.cs",
        ];
        assert_eq!(windows_scope(&changed), AppScope::Wrapper);
        for path in [
            "apps/windows/Flash.Bridge.Tests/LogTests.cs",
            "apps/windows/Directory.Build.props",
            "apps/windows/Directory.Packages.props",
            "apps/windows/global.json",
        ] {
            assert_eq!(windows_scope(&[path]), AppScope::Wrapper, "{path}");
        }
    }

    #[test]
    fn windows_scope_design_files_are_app() {
        let changed = [
            "design/generated/FlashTokens.xaml",
            "design/icon/gen-svg.js",
        ];
        assert_eq!(windows_scope(&changed), AppScope::App);
    }

    #[test]
    fn windows_scope_ignores_other_paths() {
        let changed = [
            "core/flash-core/src/lib.rs",
            "README.md",
            "apps/windows/flash.slnx",
            "apps/windows/TestResults/x.trx",
            "design/tokens/size.tokens.json",
            "design/README.md",
        ];
        assert_eq!(windows_scope(&changed), AppScope::None);
        assert_eq!(windows_scope(&[]), AppScope::None);
    }

    #[test]
    fn windows_scope_mac_paths_are_none() {
        let changed = [
            "apps/mac/Flash/Sources/FlashKit/Launcher/SearchSession.swift",
            "apps/mac/FlashCore/Sources/FlashCore/Core.swift",
        ];
        assert_eq!(windows_scope(&changed), AppScope::None);
    }

    #[test]
    fn mac_scope_windows_paths_are_none() {
        let changed = [
            "apps/windows/Flash.Core/Native/NativeMethods.g.cs",
            "apps/windows/flash.slnx",
        ];
        assert_eq!(mac_scope(&changed), AppScope::None);
    }

    #[test]
    fn linux_scope_app_and_other_paths() {
        assert_eq!(linux_scope(&["apps/linux/src/main.rs"]), AppScope::App);
        assert_eq!(
            linux_scope(&["apps/linux/Cargo.toml", "README.md"]),
            AppScope::App
        );
        assert_eq!(
            linux_scope(&[
                "core/flash-core/src/lib.rs",
                "apps/mac/Flash/Package.swift",
                "apps/windows/Flash.App.slnx",
                "apps/linux",
            ]),
            AppScope::None
        );
        assert_eq!(linux_scope(&[]), AppScope::None);
    }

    #[test]
    fn markdown_inside_a_crate_belongs_to_the_crate() {
        let changed = ["core/flash-core/README.md", "README.md"];
        assert_eq!(scope(&changed, &workspace()), crates(&["flash-core"]));
    }

    #[test]
    fn the_rendered_line_is_what_the_recipe_reads() {
        assert_eq!(Scope::None.render(), "none");
        assert_eq!(Scope::Workspace("justfile".to_owned()).render(), "all");
        assert_eq!(
            crates(&["flash-store", "flash-core"]).render(),
            "flash-core flash-store"
        );
    }

    #[test]
    fn the_app_scope_renders_the_word_the_recipe_reads() {
        assert_eq!(AppScope::None.render(), "none");
        assert_eq!(AppScope::App.render(), "app");
        assert_eq!(AppScope::Wrapper.render(), "wrapper");
    }

    fn two_members() -> Vec<Member> {
        let workspace = "[workspace]\nmembers = [\"search\", \"ffi/\"]\n";
        members(workspace, |dir| match dir {
            "search" => Ok("[package]\nname = \"flash-search\"\n".to_owned()),
            "ffi/" => Ok("[package]\nname = \"flash-ffi\"\n".to_owned()),
            other => Err(TaskError::Config(format!("unexpected {other}"))),
        })
        .unwrap()
    }

    #[test]
    fn members_come_from_the_manifests() {
        assert_eq!(
            two_members(),
            vec![
                Member {
                    name: "flash-search".to_owned(),
                    dir: "core/search".to_owned()
                },
                Member {
                    name: "flash-ffi".to_owned(),
                    dir: "core/ffi".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_member_folder_maps_its_files_to_the_member() {
        assert_eq!(
            scope(&["core/search/src/lib.rs"], &two_members()),
            crates(&["flash-search"])
        );
    }

    #[test]
    fn glob_members_are_refused() {
        let workspace = "[workspace]\nmembers = [\"crates/*\"]\n";
        assert_eq!(
            members(workspace, |_| Ok(String::new()))
                .unwrap_err()
                .to_string(),
            "core/Cargo.toml: member crates/* is not a plain folder"
        );
    }

    #[test]
    fn a_manifest_without_a_workspace_is_refused() {
        assert_eq!(
            members("[package]\nname = \"x\"\n", |_| Ok(String::new()))
                .unwrap_err()
                .to_string(),
            "core/Cargo.toml: no [workspace] members"
        );
    }

    #[test]
    fn nul_separated_git_output_splits_into_paths() {
        let paths: Vec<&str> = split_nul("core/a b.rs\0README.md\0").collect();
        assert_eq!(paths, ["core/a b.rs", "README.md"]);
        assert_eq!(split_nul("").count(), 0);
    }

    #[test]
    fn sdk_files_select_the_crates_that_read_them_and_plugin_files_none() {
        assert_eq!(
            scope(&["sdk/runner/runner.mts"], &workspace()),
            crates(&["flash-plugin-host"])
        );
        assert_eq!(
            scope(&["sdk/schema/v1/examples/query.request.json"], &workspace()),
            crates(&["flash-plugin-host", "flash-plugin-protocol"])
        );
        assert_eq!(scope(&["plugins/uuid/main.ts"], &workspace()), Scope::None);
        assert!(sdk_scope(&["plugins/uuid/main.ts"]));
        assert!(sdk_scope(&["core/flash-plugin-protocol/src/row.rs"]));
        assert!(sdk_scope(&[
            "core/flash-plugin-host/tests/fixtures/normal/main.mts"
        ]));
        assert!(!sdk_scope(&["core/flash-core/src/lib.rs"]));
    }
}
